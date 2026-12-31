//! A walk through the app on a real device, with a picture of every screen:
//! `uxide test ios android`. It needs the servers of dev/homeserver.

#[uxide::tests]
mod tests {
    use uxide::{
        prelude::{hide_keyboard, sleep, timestamp},
        testing::Driver,
    };

    async fn sign_in(app: &Driver, name: &str, password: &str) {
        app.type_into("Server", "http://localhost:8008").await;
        app.tap("Continue").await;
        app.see("Use your account").await;
        app.type_into("User name", name).await;
        app.type_into("Password", password).await;
        app.tap("Sign in").await;
        app.see("Search rooms").await;
    }

    async fn accounts(app: Driver) {
        if app.headless().is_some() {
            return; // src/tests.rs does it without a device.
        }
        app.see("A quiet place to talk").await;
        app.screenshot("server").await;
        sign_in(&app, "admin", "admin").await;
        app.see("General").await;
        app.screenshot("rooms").await;
        app.tap("Accounts").await;
        app.see("@admin:localhost").await;
        app.screenshot("accounts").await;
    }

    async fn a_room(app: Driver) {
        if app.headless().is_some() {
            return;
        }
        sign_in(&app, "ala", "ala-dev-password").await;
        app.tap("New chat").await;
        app.type_into("Name, @name:server or #room:server", "ola")
            .await;
        app.see("@ola:localhost").await;
        app.screenshot("new-chat").await;
        app.tap("Create a room").await;
        app.see("Messages are encrypted").await;
        app.type_into("Name", "Lake on Saturday").await;
        app.screenshot("new-room").await;
        app.tap("Create the room").await;
        app.see("Attach").await;
        app.type_into("Message", "Who brings the boat?").await;
        app.tap("Send").await;
        app.see("Who brings the boat?").await;
        app.screenshot("room").await;
        app.long_press("Who brings the boat?").await;
        app.screenshot("message-menu").await;
        app.tap("Reply").await;
        app.see("Reply to").await;
        app.screenshot("reply").await;
        app.tap("Cancel").await;
        app.tap("About this room").await;
        app.see("People (1)").await;
        app.screenshot("details").await;
        app.tap("Invite").await;
        app.type_into("Name or @name:server", "ola").await;
        app.tap("@ola:localhost").await;
        app.see("People (2)").await;
        app.screenshot("invited").await;
        app.tap("Leave the room").await;
        app.tap("OK").await;
        app.see("Search rooms").await;
    }

    async fn keys(app: Driver) {
        if app.headless().is_some() {
            return;
        }
        // A new account each time: its keys are made on this phone.
        app.type_into("Server", "http://localhost:8008").await;
        app.tap("Continue").await;
        app.tap("Create an account").await;
        app.type_into("New user name", &format!("tour-{}", timestamp()))
            .await;
        app.type_into("New password", "a-long-dev-password").await;
        app.type_into("Invitation code of the server", "dev-token")
            .await;
        app.screenshot("register").await;
        app.tap("Create the account").await;
        app.see("Keep your messages").await;
        app.screenshot("no-rooms").await;
        app.tap("Keep your messages").await;
        app.see("Make a recovery key").await;
        app.screenshot("security").await;
        app.tap("Make a recovery key").await;
        app.see("This is shown only once").await;
        app.screenshot("recovery-key").await;
    }

    /// Two phones at the same time call each other: ala on an iPhone, ola on Android.
    async fn call(app: Driver) {
        if app.headless().is_some() {
            return;
        }
        let me = if cfg!(target_os = "ios") {
            "ala"
        } else {
            "ola"
        };
        sign_in(&app, me, &format!("{me}-dev-password")).await;
        // The phone asks about notifications now.
        sleep(5_000).await;
        app.tap("ala-and-ola").await;
        app.see("Attach").await;
        app.tap("Video call").await;
        for picture in ["call-1", "call-2", "call-3", "call-4"] {
            sleep(12_000).await;
            app.screenshot(picture).await;
        }
    }

    /// The screens that a new account can show by itself.
    async fn settings(app: Driver) {
        if app.headless().is_some() {
            return;
        }
        sign_in(&app, "admin", "admin").await;
        sleep(5_000).await; // the phone asks about notifications
        // Not the whole name: the field would be the first thing with that text.
        app.type_into("Search rooms", "Rus").await;
        sleep(1_000).await;
        hide_keyboard();
        app.tap("Rust").await;
        app.see("Attach").await;
        let sent = timestamp();
        app.type_into("Message", &format!("**Bold**, _soft_ and `code` {sent}"))
            .await;
        app.tap("Send").await;
        app.type_into("Message", "> quoted\n\n- one\n- two").await;
        app.tap("Send").await;
        app.see("quoted").await;
        app.screenshot("formatted").await;
        hide_keyboard();
        sleep(1_000).await;
        app.choose("Attach", "Poll").await;
        app.type_into("Question", "Tea or milk?").await;
        app.type_into("Answer 1", "Tea").await;
        app.type_into("Answer 2", "Milk").await;
        app.screenshot("new-poll").await;
        app.tap("Ask").await;
        app.see("0 votes").await;
        app.screenshot("poll").await;
        app.tap("About this room").await;
        app.see("Search").await;
        app.screenshot("about-room").await;
        app.tap("Who can join and read").await;
        app.see("Who can join").await;
        app.screenshot("access").await;
        app.back().await;
        app.back().await;
        app.back().await;
        app.tap("Accounts").await;
        app.tap("Settings").await;
        app.see("Devices").await;
        app.screenshot("settings").await;
        app.tap("Devices").await;
        app.see("this device").await;
        app.screenshot("devices").await;
        app.back().await;
        app.tap("Notifications").await;
        app.see("Words that always notify you").await;
        app.screenshot("notifications").await;
    }
}
