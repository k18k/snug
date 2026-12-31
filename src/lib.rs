pub mod matrix;

use matrix_sdk::{Client, config::SyncSettings};
use uxide::prelude::*;

#[component]
fn RoomsList(client: Client) -> impl IntoView {
    let names: Vec<String> = client
        .rooms()
        .iter()
        .map(|r| r.name().unwrap_or("unnamed room".to_string()))
        .collect();
    ux! {
        View {
        for room_name in names {

            Text { "{room_name}"}
        }
    }
    }
}

#[component]
fn App() -> impl IntoView {
    let matrix_client: Signal<Option<Client>> = signal(None);
    let init_err: Signal<Option<String>> = signal(None);
    uxide::spawn(async move {
        match matrix::sign_in("http://localhost:8008", "admin", "admin").await {
            Ok(client) => {
                let _ = client.sync_once(SyncSettings::default()).await;
                matrix_client.update(|mc| *mc = Some(client));
            }
            Err(err) => {
                init_err.update(|ie| *ie = Some(err.to_string()));
            }
        }
    });

    ux! {
        Stack {
            title: "Snug",
            View {
                padding: 24,
                gap: 16,
                if let Some(err) = init_err.get() {
                    Text {"{err}"}
                } else if matrix_client.get().is_some() {
                    if let Some(user_id) = matrix_client.get().and_then(|client| Some(client.user_id()?.to_string())) {
                        Text {"Welcome {user_id}"}
                        RoomsList { client: matrix_client.get().unwrap() }
                    } else {
                        Text {"Oops, you do not have a user id!"}
                    }
                } else {
                    Text { "loading"}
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

// Without a device: cargo test. On real views: uxide test ios android web
#[uxide::tests]
mod tests {
    use uxide::testing::Driver;

    async fn the_button_counts(app: Driver) {
        app.tap("Add one").await;
        app.see("Count: 1").await;
    }
}
