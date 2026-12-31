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
mod preview;
mod profile;
mod rich;
mod room;
mod rooms;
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
    sign_in::SignIn,
    ui::{Notice, Waiting},
};

#[derive(Route)]
pub enum Page {
    #[route("/")]
    Home,
    #[route("/{user}/{room}")]
    Room { user: String, room: String },
}

#[component]
pub fn App() -> impl IntoView {
    ui::set_colors();
    let accounts = Accounts::new();
    provide_context(accounts);
    spawn(accounts.restore());
    Notifications::on_token(move |token| spawn(accounts.push_to(token)));
    keep_splash_while(move || matches!(accounts.get(), Load::Loading));

    routes(
        || Page::Home,
        move |page| match &page {
            Page::Home => {}
            Page::Room { user, room } => room::arrive(accounts, user, room),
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

impl uxide::Runtime for Tokio {
    fn enter(&self, run: &mut dyn FnMut()) {
        let _inside = TOKIO.enter();
        run();
    }
    fn background(&self, work: Box<dyn FnOnce() + Send>) {
        TOKIO.spawn_blocking(work);
    }
}

#[uxide::main]
fn main() {
    uxide::set_runtime(Tokio);
    uxide::launch(App);
}
