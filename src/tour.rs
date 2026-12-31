//! A walk through the app on a real device, with a picture of every screen:
//! `uxide test ios android`. It needs the servers of dev/homeserver.

#[uxide::tests]
mod tests {
    use uxide::testing::Driver;

    async fn accounts(app: Driver) {
        if app.headless().is_some() {
            return; // src/tests.rs does it without a device.
        }
        app.see("A quiet place to talk").await;
        app.screenshot("1-server").await;
        app.type_into("Server", "http://localhost:8008").await;
        app.tap("Continue").await;
        app.see("Use your account").await;
        app.screenshot("2-sign-in").await;
        app.type_into("User name", "admin").await;
        app.type_into("Password", "admin").await;
        app.tap("Sign in").await;
        app.see("General").await;
        app.screenshot("3-rooms").await;
        app.tap("Accounts").await;
        app.see("@admin:localhost").await;
        app.screenshot("4-accounts").await;
    }
}
