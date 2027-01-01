//! All accounts of this phone. The first one is on the screen.

use std::cell::Cell;

use matrix_sdk::{Client, SessionChange};
use uxide::{notifications::PushToken, prelude::*};

use crate::{
    account::{Account, Saved, Store},
    call,
    error::{Error, explain},
    notifications,
};

pub const KEY: &str = "accounts";

#[derive(Clone, Copy)]
pub struct Accounts(Signal<Load<Vec<Account>>>);

impl Accounts {
    pub fn new() -> Self {
        Self(signal(Load::Loading))
    }

    pub fn get(self) -> Load<Vec<Account>> {
        self.0.get()
    }

    pub fn list(self) -> Vec<Account> {
        match self.0.get() {
            Load::Ready(accounts) => accounts,
            Load::Loading | Load::Failed(_) => Vec::new(),
        }
    }

    /// Opens what was signed in when the app was last used.
    pub async fn restore(self) {
        self.0.set(Load::Loading);
        self.0.set(match self.try_restore().await {
            Ok(accounts) => Load::Ready(accounts),
            Err(error) => Load::Failed(explain(&error)),
        });
    }

    async fn try_restore(self) -> Result<Vec<Account>, Error> {
        let root = Store::root()?;
        let mut saved: Vec<Saved> = match Secrets::get(KEY).await {
            Some(saved) => serde_json::from_str(&saved)?,
            None => Vec::new(),
        };
        // The Keychain of iOS outlives an app that was deleted, but the folders do not. A session
        // without its encryption keys is broken for good, so it is dropped.
        saved.retain(|saved| root.join(&saved.store.folder).exists());
        // Folders of sign-ins that were never finished.
        for folder in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            if !saved
                .iter()
                .any(|saved| *saved.store.folder == *folder.file_name())
            {
                std::fs::remove_dir_all(folder.path())?;
            }
        }
        let mut accounts = Vec::new();
        for saved in saved {
            let account = Account::restore(saved).await?;
            self.watch(account.clone());
            accounts.push(account);
        }
        Ok(accounts)
    }

    /// Signs out of everything on this phone, for when the accounts cannot be opened.
    pub async fn forget_all(self) {
        Secrets::remove(KEY).await;
        self.restore().await;
    }

    /// Takes a client that has just signed in, and shows it.
    pub async fn add(self, client: Client, store: Store) -> Result<(), Error> {
        let account = Account::start(client, store).await?;
        self.watch(account.clone());
        let mut accounts = self.list();
        accounts.insert(0, account);
        self.present(accounts).await;
        notifications::ask();
        Ok(())
    }

    pub async fn show(self, account: &Account) {
        let mut accounts = self.list();
        accounts.sort_by_key(|other| other != account);
        self.present(accounts).await;
    }

    /// Shows another account. The sheet that this was asked for in closes at once: after saving,
    /// it could be one that the user has opened since.
    async fn present(self, accounts: Vec<Account>) {
        dismiss();
        self.set(accounts).await;
    }

    /// Signs out here even if the server cannot be told; then the error says so.
    pub async fn sign_out(self, account: &Account) -> Result<(), Error> {
        let told = account.client.logout().await;
        self.remove(account).await?;
        Ok(told?)
    }

    async fn remove(self, account: &Account) -> Result<(), Error> {
        account.sync.stop().await;
        self.set(
            self.list()
                .into_iter()
                .filter(|other| other != account)
                .collect(),
        )
        .await;
        account.store.delete()
    }

    async fn set(self, accounts: Vec<Account>) {
        self.0.set(Load::Ready(accounts));
        self.save().await;
    }

    async fn save(self) {
        let saved: Vec<Saved> = self
            .list()
            .iter()
            .filter_map(|account| Saved::of(&account.client, &account.store))
            .collect();
        match serde_json::to_string(&saved) {
            Ok(saved) => Secrets::set(KEY, saved).await,
            Err(error) => alert("The accounts were not saved", &error),
        }
    }

    /// iOS ends an app that sleeps with a database open for writing, if it shares that with another program:
    /// here the one for push messages, which looks for news as long as the app is behind.
    pub fn rest_behind(self) {
        if !cfg!(target_os = "ios") {
            return;
        }
        let was_behind = Cell::new(false);
        effect(move || {
            // A call goes on behind the lock, and it needs the keys of those who join.
            let is_behind = app_state() == AppState::Background && !call::is_running();
            if was_behind.replace(is_behind) == is_behind {
                return;
            }
            for account in uxide::untrack(|| self.list()) {
                spawn(async move {
                    if is_behind {
                        account.sync.stop().await;
                    } else {
                        account.sync.start().await;
                    }
                });
            }
        });
    }

    /// Tells the servers of all accounts where this phone is, also of one that comes later.
    pub fn keep_reachable(self) {
        effect(move || {
            let some = matches!(self.get(), Load::Ready(accounts) if !accounts.is_empty());
            if some && notifications::are_wanted() {
                spawn(async move {
                    if let Some(token) = notifications::token().await {
                        self.push_to(token).await;
                    }
                });
            }
        });
        // The sync of the app hears of everything itself while it is in front.
        Notifications::on_message(|_| false);
        // Apple and Google may give a new one at any time.
        Notifications::on_token(move |token| spawn(self.push_to(token)));
    }

    /// Tells every server the push token of this phone.
    pub async fn push_to(self, token: PushToken) {
        for account in self.list() {
            // It is sent again at the next start.
            let _ = notifications::send_to(&account, token.clone()).await;
        }
    }

    /// Shows news, keeps new tokens, and leaves when the server has ended the session.
    fn watch(self, account: Account) {
        spawn(notifications::show_news(account.clone()));
        let mut changes = account.client.subscribe_to_session_changes();
        spawn(async move {
            while let Ok(change) = changes.recv().await {
                match change {
                    SessionChange::TokensRefreshed => self.save().await,
                    SessionChange::UnknownToken(_) => {
                        if self.list().contains(&account) {
                            let removed = self.remove(&account).await;
                            alert(
                                "Signed out",
                                &format!("The server ended the session of {}.", account.user_id),
                            );
                            return removed.unwrap_or_else(|error| {
                                alert("Not everything was deleted", &error)
                            });
                        }
                    }
                }
            }
        });
    }
}
