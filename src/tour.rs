//! A walk through the app on a real device, with a picture of every screen:
//! `uxide test ios android`. It needs the servers of dev/homeserver.

#[uxide::tests]
mod tests {
    use uxide::testing::Driver;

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
}
