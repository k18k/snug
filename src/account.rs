//! One signed-in account: its session, its store on this device and its sync.

use std::{path::PathBuf, sync::Arc};

use matrix_sdk::{
    AuthSession, Client, ClientBuilder, SqliteStoreConfig, ThreadingSupport,
    authentication::{matrix::MatrixSession, oauth::OAuthSession},
    config::SyncSettings,
    encryption::{BackupDownloadStrategy, EncryptionSettings},
    executor::{AbortOnDrop, JoinHandleExt, spawn},
    reqwest::Url,
    ruma::{OwnedUserId, TransactionId, api::FeatureFlag},
    search_index::SearchIndexStoreKind,
    sliding_sync::Version,
};
use matrix_sdk_ui::sync_service::SyncService;
use serde::{Deserialize, Serialize};

use crate::error::Error;

/// What the secure storage of the phone keeps of an account.
#[derive(Serialize, Deserialize)]
pub struct Saved {
    homeserver: Url,
    session: Session,
    pub store: Store,
}

#[derive(Serialize, Deserialize)]
enum Session {
    OAuth(OAuthSession),
    Matrix(MatrixSession),
}

/// The folder with the encrypted databases of one account, and the key to them.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Store {
    pub folder: String,
    key: [u8; 32],
}

/// Whom to trust about servers: the same list as in Firefox.
#[cfg(target_os = "android")]
fn authorities() -> Result<Vec<matrix_sdk::reqwest::Certificate>, Error> {
    Ok(webpki_root_certs::TLS_SERVER_ROOT_CERTS
        .iter()
        .map(|authority| matrix_sdk::reqwest::Certificate::from_der(authority))
        .collect::<Result<_, _>>()?)
}

impl Store {
    pub fn new() -> Result<Self, Error> {
        let mut key = [0; 32];
        getrandom::fill(&mut key)?;
        Ok(Self {
            folder: TransactionId::new().to_string(),
            key,
        })
    }

    /// The folder that has the folders of all accounts. Only on the main thread.
    pub fn root() -> Result<PathBuf, Error> {
        Ok(uxide::data_dir()
            .ok_or("This device has no place for files.")?
            .join("accounts"))
    }

    /// A client that keeps its data here. It still needs a homeserver.
    pub fn client(&self) -> Result<ClientBuilder, Error> {
        let config = SqliteStoreConfig::new(Self::root()?.join(&self.folder)).key(Some(&self.key));
        let words = SearchIndexStoreKind::EncryptedDirectory(
            Self::root()?.join(&self.folder).join("words"),
            self.key.iter().map(|byte| format!("{byte:02x}")).collect(),
        );
        let client = Client::builder();
        #[cfg(target_os = "android")]
        let client = client
            .disable_built_in_root_certificates()
            .add_root_certificates(authorities()?);
        Ok(client
            .search_index_store(words)
            .sqlite_store_with_config_and_cache_path(config, None::<PathBuf>)
            .handle_refresh_tokens()
            .with_threading_support(ThreadingSupport::Enabled {
                with_subscriptions: false,
            })
            .with_encryption_settings(EncryptionSettings {
                auto_enable_cross_signing: true,
                auto_enable_backups: true,
                backup_download_strategy: BackupDownloadStrategy::AfterDecryptionFailure,
            }))
    }

    pub fn delete(&self) -> Result<(), Error> {
        Ok(std::fs::remove_dir_all(Self::root()?.join(&self.folder))?)
    }
}

#[derive(Clone)]
pub struct Account {
    pub user_id: OwnedUserId,
    pub client: Client,
    pub sync: Arc<SyncService>,
    pub store: Store,
    /// The sync for servers without sliding sync. It ends with the account.
    _classic_sync: Option<Arc<AbortOnDrop<()>>>,
}

impl PartialEq for Account {
    fn eq(&self, other: &Self) -> bool {
        self.store == other.store
    }
}

impl Account {
    /// Starts to sync a client that is signed in.
    pub async fn start(client: Client, store: Store) -> Result<Self, Error> {
        let user_id = client
            .user_id()
            .ok_or("The server gave no user ID.")?
            .to_owned();

        // Without a connection the newest sync the last answer spoke of is still right; without
        // any answer yet, the service waits for the server and the common one is a good guess.
        let version = match client.supported_versions().await {
            Ok(server) => {
                let has = |feature| server.features.contains(&FeatureFlag::from(feature));
                if has("org.matrix.simplified_msc3575.stable") {
                    Version::Stable
                } else if has("org.matrix.simplified_msc3575") {
                    Version::Unstable
                } else {
                    Version::None
                }
            }
            Err(_) => Version::Unstable,
        };
        let classic = matches!(version, Version::None);
        // The room list of the SDK wants a version even if it only shows what classic sync brings.
        client.set_sliding_sync_version(if classic { Version::Unstable } else { version });
        let sync = Arc::new(
            SyncService::builder(client.clone())
                .with_offline_mode()
                .build()
                .await?,
        );

        let classic_sync = if classic {
            let client = client.clone();
            let forever = async move {
                while client.sync(SyncSettings::default()).await.is_err() {
                    matrix_sdk::sleep::sleep(std::time::Duration::from_secs(5)).await;
                }
            };
            Some(Arc::new(spawn(forever).abort_on_drop()))
        } else {
            sync.start().await;
            None
        };
        Ok(Self {
            user_id,
            client,
            sync,
            store,
            _classic_sync: classic_sync,
        })
    }

    pub async fn restore(saved: Saved) -> Result<Self, Error> {
        let client = saved
            .store
            .client()?
            .homeserver_url(saved.homeserver)
            .build()
            .await?;
        client
            .restore_session(match saved.session {
                Session::OAuth(session) => AuthSession::from(session),
                Session::Matrix(session) => session.into(),
            })
            .await?;
        Self::start(client, saved.store).await
    }

    /// `None` once the account is signed out.
    pub fn to_save(&self) -> Option<Saved> {
        Some(Saved {
            homeserver: self.client.homeserver(),
            session: match self.client.session()? {
                AuthSession::OAuth(session) => Session::OAuth(*session),
                AuthSession::Matrix(session) => Session::Matrix(session),
                _ => return None,
            },
            store: self.store.clone(),
        })
    }
}
