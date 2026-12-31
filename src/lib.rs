// The types of matrix-sdk are nested deeply: tokio::spawn needs more steps to see that they are Send.
#![recursion_limit = "256"]

pub mod matrix;

use std::sync::LazyLock;

use tokio::{runtime::Runtime, sync::watch};
use uxide::prelude::*;

#[derive(Clone, PartialEq)]
enum Session {
    SigningIn,
    SignedIn { user_id: String, rooms: Vec<String> },
    Failed(String),
}

/// Runs on tokio's threads, so it never holds up the screen. Each change goes to `updates`.
async fn run_session(updates: &watch::Sender<Session>) -> Result<(), matrix::Error> {
    let client = matrix::sign_in("http://localhost:8008", "admin", "admin").await?;
    let user_id = client
        .user_id()
        .ok_or("the server gave no user id")?
        .to_string();
    loop {
        let rooms = matrix::next_room_names(&client).await?;
        updates.send_replace(Session::SignedIn {
            user_id: user_id.clone(),
            rooms,
        });
    }
}

#[component]
fn App() -> impl IntoView {
    let session = signal(Session::SigningIn);
    let (updates, mut latest) = watch::channel(Session::SigningIn);

    let in_background = TOKIO.spawn(async move {
        if let Err(error) = run_session(&updates).await {
            updates.send_replace(Session::Failed(error.to_string()));
        }
    });
    uxide::on_cleanup(move || in_background.abort());

    uxide::spawn(async move {
        while latest.changed().await.is_ok() {
            session.set(latest.borrow_and_update().clone());
        }
    });

    ux! {
        Stack {
            title: "Snug",
            View {
                padding: 24,
                gap: 16,
                match session.get() {
                    Session::SigningIn => Text { "Signing in…" },
                    Session::Failed(error) => Text { "{error}" },
                    Session::SignedIn { user_id, rooms } => View {
                        gap: 8,
                        Text { "Welcome {user_id}" }
                        for room in rooms.clone() {
                            Text { "{room}" }
                        }
                    },
                }
            }
        }
    }
}

/// The threads for everything that waits for the network.
static TOKIO: LazyLock<Runtime> = LazyLock::new(|| Runtime::new().expect("tokio could not start"));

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
