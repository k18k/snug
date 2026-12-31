//! One signed-in account: its session, its store on this device and its sync.

use std::{path::PathBuf, sync::Arc};

use matrix_sdk::{
    AuthSession, Client, ClientBuilder, SessionTokens, SqliteStoreConfig, ThreadingSupport,
    authentication::{matrix::MatrixSession, oauth::OAuthSession},
    config::SyncSettings,
    cross_process_lock::CrossProcessLockConfig,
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

/// Who holds the databases while the app itself runs.
pub const APP: &str = "app";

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
    /// `holder` tells the app from the code that runs for a push message: both may use the databases.
    pub fn client(&self, holder: &str) -> Result<ClientBuilder, Error> {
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
            .cross_process_store_config(CrossProcessLockConfig::multi_process(holder))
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

/// Where the encrypted store has the tokens of an OAuth session. A server gives out each of them once, and
/// both the app and the code for push messages may ask for new ones.
const TOKENS: &[u8] = b"snug.tokens";

async fn kept_tokens(client: &Client) -> Result<Option<SessionTokens>, Error> {
    let kept = client.state_store().get_custom_value(TOKENS).await?;
    Ok(kept.map(|kept| serde_json::from_slice(&kept)).transpose()?)
}

/// Waits for something async where the SDK wants an answer at once, on any of its threads.
fn wait<T: Send>(work: impl Future<Output = Result<T, Error>> + Send) -> Result<T, Error> {
    std::thread::scope(|scope| scope.spawn(|| crate::TOKIO.block_on(work)).join())
        .map_err(|_| "The tokens were not read.")?
}

/// Lets only one of both renew the session at a time, and the other one take over what it got. To be called
/// before the client has a session.
pub async fn share_tokens(client: &Client, holder: &str) -> Result<(), Error> {
    client.set_session_callbacks(
        Box::new(|client| {
            wait(async move { Ok(kept_tokens(&client).await?.ok_or("No tokens.")?) })
        }),
        Box::new(|client| {
            wait(async move {
                let tokens = client.session_tokens().ok_or("No session.")?;
                let tokens = serde_json::to_vec(&tokens)?;
                client
                    .state_store()
                    .set_custom_value(TOKENS, tokens)
                    .await?;
                Ok(())
            })
        }),
    )?;
    let lock = client.oauth();
    Ok(lock
        .enable_cross_process_refresh_lock(holder.into())
        .await?)
}

impl Saved {
    /// The client of this account, signed in but without a sync.
    pub async fn open(self, holder: &str) -> Result<(Client, Store), Error> {
        let client = self
            .store
            .client(holder)?
            .homeserver_url(self.homeserver)
            .build()
            .await?;
        client
            .restore_session(match self.session {
                Session::OAuth(mut session) => {
                    share_tokens(&client, holder).await?;
                    if let Some(newest) = kept_tokens(&client).await? {
                        session.user.tokens = newest;
                    }
                    AuthSession::from(session)
                }
                Session::Matrix(session) => session.into(),
            })
            .await?;
        Ok((client, self.store))
    }

    /// `None` once the account is signed out.
    pub fn of(client: &Client, store: &Store) -> Option<Self> {
        Some(Self {
            homeserver: client.homeserver(),
            session: match client.session()? {
                AuthSession::OAuth(session) => Session::OAuth(*session),
                AuthSession::Matrix(session) => Session::Matrix(session),
                _ => return None,
            },
            store: store.clone(),
        })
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
        let (client, store) = saved.open(APP).await?;
        Self::start(client, store).await
    }
}
