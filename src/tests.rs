//! Tests of the whole app without a device. They need the servers of dev/homeserver.

use std::{
    process::Command,
    time::{Duration, Instant},
};

use uxide::headless::Headless;

use crate::{App, Tokio};

const PASSWORD_SERVER: &str = "http://localhost:8008";
const OAUTH_SERVER: &str = "http://localhost:8009";

/// Runs a test on a thread that never ends. Uxide keeps the running tasks in a thread-local, and
/// what they hold cannot be dropped any more when the thread is ending (see UXIDE-NOTES.md).
fn on_a_phone(test: impl FnOnce() + Send + 'static) {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(test));
        done.send(result.map_err(|_| "it failed, see above"))
            .unwrap();
        loop {
            std::thread::park();
        }
    });
    finished.recv().unwrap().unwrap();
}

struct Phone(Headless);

impl Phone {
    fn new() -> Self {
        Tokio::start();
        let phone = Self(Headless::mount(App));
        assert!(phone.0.reply_native("Secrets.get", None::<String>));
        phone
    }

    /// Lets the app and the server work until something is true.
    fn wait(&self, what: &str, done: impl Fn(&Headless) -> bool) {
        let start = Instant::now();
        while !done(&self.0) {
            let shown = (self.0.texts(), self.0.dialogs(), self.0.errors());
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "waited for {what}, but there is {shown:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
            self.0.advance(10);
            self.0.reply_native("Secrets.set", ());
        }
    }

    fn see(&self, text: &str) {
        self.wait(text, |app| {
            app.texts().iter().any(|shown| shown.contains(text))
        });
    }

    fn see_dialog(&self, text: &str) {
        self.wait(text, |app| {
            app.dialogs().iter().any(|shown| shown.contains(text))
        });
    }

    fn find_server(&self, server: &str) {
        assert!(self.0.type_text("Server", server));
        assert!(self.0.tap("Continue"));
    }

    fn sign_in(name: &str, password: &str) -> Self {
        let phone = Self::new();
        phone.password(name, password);
        phone
    }

    fn password(&self, name: &str, password: &str) {
        self.find_server(PASSWORD_SERVER);
        self.wait("the form", |app| app.type_text("User name", name));
        assert!(self.0.type_text("Password", password));
        assert!(self.0.tap("Sign in"));
    }
}

#[test]
fn signs_in_with_a_password() {
    on_a_phone(|| {
        let phone = Phone::sign_in("admin", "admin");
        phone.see("General");
        phone.see("Rust");
    });
}

#[test]
fn searches_the_rooms() {
    on_a_phone(|| {
        let phone = Phone::sign_in("admin", "admin");
        phone.see("General");
        assert!(phone.0.type_text("Search rooms", "gen"));
        phone.wait("only one room", |app| {
            !app.texts().contains(&"Rust".to_owned())
        });
        phone.see("General");
        assert!(phone.0.type_text("Search rooms", "no such room"));
        phone.see("No room with this name");
    });
}

#[test]
fn several_accounts_and_signing_out() {
    on_a_phone(|| {
        let phone = Phone::sign_in("admin", "admin");
        phone.see("General");
        assert!(phone.0.click("Accounts"));
        phone.see("@admin:localhost");
        assert!(phone.0.click("Add an account"));
        phone.password("ala", "ala-dev-password");
        phone.see("No rooms yet");
        assert!(phone.0.click("Accounts"));
        phone.see("@ala:localhost");
        phone.see("@admin:localhost");
        assert!(phone.0.click("Sign out @ala:localhost"));
        assert!(phone.0.answer_dialog(true));
        phone.wait("one account less", |app| {
            !app.texts().contains(&"@ala:localhost".to_owned())
        });
        phone.wait("the rooms of the other", |app| {
            app.swipe_away_sheet();
            app.texts().contains(&"General".to_owned())
        });
    });
}

#[test]
fn a_wrong_password_is_explained() {
    on_a_phone(|| {
        Phone::sign_in("ala", "wrong").see_dialog("Not signed in: ");
    });
}

#[test]
fn a_server_that_is_none_is_explained() {
    on_a_phone(|| {
        let phone = Phone::new();
        phone.find_server("http://localhost:1");
        phone.see_dialog("No Matrix server answers there");
    });
}

#[test]
fn creates_an_account() {
    on_a_phone(|| {
        let phone = Phone::new();
        phone.find_server(PASSWORD_SERVER);
        phone.wait("the way to an account", |app| {
            app.click("Create an account")
        });
        let name = format!("test-{}", matrix_sdk::ruma::TransactionId::new());
        assert!(phone.0.type_text("New user name", &name));
        assert!(phone.0.type_text("New password", "a-long-dev-password"));
        assert!(
            phone
                .0
                .type_text("Invitation code of the server", "dev-token")
        );
        assert!(phone.0.tap("Create the account"));
        phone.see("No rooms yet");
    });
}

/// Plays the user in the browser: opens a page, fills in its forms, and gives the link of the app
/// that it ends with.
fn browse(page: &str) -> String {
    let jar = std::env::temp_dir().join(matrix_sdk::ruma::TransactionId::new().as_str());
    let curl = |arguments: &[&str]| {
        let mut curl = Command::new("curl");
        curl.arg("-siL").arg("-b").arg(&jar).arg("-c").arg(&jar);
        String::from_utf8(curl.args(arguments).output().unwrap().stdout).unwrap()
    };
    let mut answer = curl(&[page]);
    for _ in 0..3 {
        if let Some((_, back)) = answer.split_once("io.github.k18k.snug:///signed-in?") {
            let end = back.find(['"', '\r']).unwrap();
            return format!("io.github.k18k.snug:///signed-in?{}", &back[..end])
                .replace("&amp;", "&");
        }
        let form = answer
            .split_once("<form")
            .unwrap_or_else(|| panic!("no form and no link: {answer}"))
            .1;
        let form = form.split_once("</form>").unwrap().0;
        let value = |text: &str, name: &str| {
            Some(
                text.split_once(&format!("{name}=\""))?
                    .1
                    .split_once('"')?
                    .0
                    .to_owned(),
            )
        };
        let address = format!("{OAUTH_SERVER}{}", value(form, "action").unwrap());
        let answers = [
            ("username", "ala"),
            ("password", "ala-dev-password"),
            ("action", "approve"),
        ];
        let asked = answers
            .iter()
            .filter(|(name, _)| form.contains(&format!("name=\"{name}\"")));
        let mut fields: Vec<String> = asked
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        for input in form.split("<input type=\"hidden\"").skip(1) {
            fields.push(format!(
                "{}={}",
                value(input, "name").unwrap(),
                value(input, "value").unwrap()
            ));
        }
        let mut arguments = vec![address.as_str()];
        for field in &fields {
            arguments.extend(["--data-urlencode", field]);
        }
        answer = curl(&arguments);
    }
    panic!("the browser never came back: {answer}");
}

#[test]
fn the_newest_way_in_is_oauth() {
    on_a_phone(|| {
        let phone = Phone::new();
        phone.find_server(OAUTH_SERVER);
        phone.wait("the sign-in page", |app| app.tap("Open the sign-in page"));
        phone.wait("the browser", |app| !app.opened_urls().is_empty());
        let page = phone.0.opened_urls().remove(0);
        assert!(phone.0.open_link(&browse(&page)));
        phone.see("No rooms yet");
        assert!(phone.0.click("Accounts"));
        phone.see("@ala:localhost:8009");
    });
}

#[test]
fn an_oauth_sign_in_that_was_refused_is_explained() {
    on_a_phone(|| {
        let phone = Phone::new();
        phone.find_server(OAUTH_SERVER);
        phone.wait("the sign-in page", |app| app.tap("Open the sign-in page"));
        phone.wait("the browser", |app| !app.opened_urls().is_empty());
        let page = phone.0.opened_urls().remove(0);
        let state = page
            .split("state=")
            .nth(1)
            .unwrap()
            .split('&')
            .next()
            .unwrap();
        let back = format!("io.github.k18k.snug:///signed-in?state={state}&error=access_denied");
        assert!(phone.0.open_link(&back));
        phone.see_dialog("Not signed in: ");
    });
}

#[test]
fn signs_in_with_sso() {
    on_a_phone(|| {
        let phone = Phone::new();
        phone.find_server(PASSWORD_SERVER);
        phone.wait("the button", |app| app.tap("Continue with Test SSO"));
        phone.wait("the browser", |app| !app.opened_urls().is_empty());
        let page = phone.0.opened_urls().remove(0);
        let back = browse(&page);
        assert!(phone.0.open_link(&back), "{back}");
        phone.see("No rooms yet");
    });
}
