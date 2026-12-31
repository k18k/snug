pub mod matrix;

use uxide::prelude::*;

#[component]
fn App() -> impl IntoView {
    let count = signal(0);

    ux! {
        Stack {
            title: "Snug",
            View {
                padding: 24,
                gap: 16,
                Text { font_size: 28, bold: true, "Count: {count}" }
                Button { on_click: move || count.update(|n| *n += 1), "Add one" }
            }
        }
    }
}

#[uxide::main]
fn main() {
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
