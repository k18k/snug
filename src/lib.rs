// The types of matrix-sdk are nested deeply: tokio::spawn needs more steps to see that they are Send.
#![recursion_limit = "256"]

mod access;
mod account;
mod accounts;
mod action;
mod call;
mod composer;
mod describe;
mod details;
mod error;
mod look_back;
mod me;
mod media;
mod menu;
mod message;
mod new_chat;
mod notifications;
mod people;
mod poll;
mod profile;
mod rich;
mod room;
mod rooms;
mod rows;
mod security;
mod sign_in;
mod sound;
mod spaces;
#[cfg(test)]
mod tests;
mod tour;
mod ui;
mod uiaa;
mod verification;

use std::sync::LazyLock;

use uxide::prelude::*;

use crate::{
    accounts::Accounts,
    rooms::Rooms,
    sign_in::{Browser, SignIn},
    ui::{Notice, Waiting},
};

#[derive(Route)]
pub enum Page {
    #[route("/")]
    Home,
    #[route("/{user}/{room}")]
    Room { user: String, room: String },
    /// Where the browser comes back to after signing in; see `sign_in::REDIRECT`.
    #[route(
        "/signed-in?code={code}&state={state}&loginToken={login_token}&error={error}&error_description={error_description}"
    )]
    SignedIn {
        code: Option<String>,
        state: Option<String>,
        login_token: Option<String>,
        error: Option<String>,
        error_description: Option<String>,
    },
}

#[component]
pub fn App() -> impl IntoView {
    ui::set_colors();
    let accounts = Accounts::new();
    let browser = Browser::default();
    provide_context(accounts);
    provide_context(browser.clone());
    spawn(accounts.restore());
    Notifications::on_token(move |token| spawn(accounts.push_to(token)));
    keep_splash_while(move || matches!(accounts.get(), Load::Loading));

    routes(
        || Page::Home,
        move |page| match &page {
            Page::Home => {}
            Page::Room { user, room } => room::arrive(accounts, user, room),
            // The SDK reads the answer itself, so it gets the same query again.
            Page::SignedIn { .. } => {
                let address = page.address();
                browser.came_back(
                    address
                        .split_once('?')
                        .map_or("", |(_, query)| query)
                        .to_owned(),
                );
            }
        },
    );

    ux! {
        match accounts.get() {
            Load::Loading => { Waiting {} }
            Load::Failed(error) => {
                View {
                    grow: 1,
                    padding_bottom: ui::space::XL,
                    background: Color::Background,
                    Notice { icon: icons::LOCK, title: "Your accounts did not open", text: error }
                    Button { on_click: move || spawn(accounts.restore()), "Try again" }
                    Button {
                        on_click: move || {
                            confirm(
                                "Start over?",
                                "This removes all accounts and their messages from this phone. They stay on their servers.",
                                move || spawn(accounts.forget_all()),
                            )
                        },
                        "Start over"
                    }
                }
            }
            Load::Ready(list) => {
                if let Some(account) = list.first().cloned() {
                    Rooms { account: account }
                } else {
                    Stack { title: "Snug", SignIn {} }
                }
            }
        }
    }
}

/// The threads for everything that waits for the network.
static TOKIO: LazyLock<tokio::runtime::Runtime> =
    LazyLock::new(|| tokio::runtime::Runtime::new().expect("tokio could not start"));

struct Tokio;

impl Tokio {
    /// Uxide enters its runtime for async code only, but a client of matrix-sdk also needs tokio
    /// when it is dropped, such as with the screen that held it. So the main thread never leaves.
    fn start() {
        std::mem::forget(TOKIO.enter());
        uxide::set_runtime(Self);
    }
}

impl uxide::Runtime for Tokio {
    fn enter(&self, run: &mut dyn FnMut()) {
        run();
    }
    fn background(&self, work: Box<dyn FnOnce() + Send>) {
        TOKIO.spawn_blocking(work);
    }
}

#[uxide::main]
fn main() {
    Tokio::start();
    uxide::launch(App);
}
