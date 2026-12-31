pub mod matrix;

use uxide::prelude::*;

#[derive(Clone, PartialEq)]
enum Session {
    SigningIn,
    SignedIn { user_id: String, rooms: Vec<String> },
    Failed(String),
}

async fn run_session(session: Signal<Session>) -> Result<(), matrix::Error> {
    let client = matrix::sign_in("http://localhost:8008", "admin", "admin").await?;
    let user_id = client
        .user_id()
        .ok_or("the server gave no user id")?
        .to_string();
    loop {
        let rooms = matrix::next_room_names(&client).await?;
        session.set(Session::SignedIn {
            user_id: user_id.clone(),
            rooms,
        });
    }
}

#[component]
fn App() -> impl IntoView {
    let session = signal(Session::SigningIn);
    uxide::spawn(async move {
        if let Err(error) = run_session(session).await {
            session.set(Session::Failed(error.to_string()));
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

struct Tokio(tokio::runtime::Runtime);

impl uxide::Runtime for Tokio {
    fn enter(&self, run: &mut dyn FnMut()) {
        let _inside = self.0.enter();
        run();
    }
    fn background(&self, work: Box<dyn FnOnce() + Send>) {
        self.0.spawn_blocking(work);
    }
}

#[uxide::main]
fn main() {
    uxide::set_runtime(Tokio(tokio::runtime::Runtime::new().unwrap()));
    uxide::launch(App);
}
