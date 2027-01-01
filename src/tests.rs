//! Tests of the whole app without a device. They need the servers of dev/homeserver.

use std::{
    process::Command,
    time::{Duration, Instant},
};

use futures_util::StreamExt;
use matrix_sdk::{
    Client, Room,
    config::SyncSettings,
    deserialized_responses::TimelineEvent,
    encryption::{
        EncryptionSettings,
        verification::{SasState, Verification, VerificationRequestState},
    },
    room::MessagesOptions,
    ruma::{
        OwnedEventId, TransactionId, UserId,
        api::client::{
            account::register,
            room::{Visibility, create_room},
            uiaa::{AuthData, RegistrationToken},
        },
        events::room::message::RoomMessageEventContent,
    },
};
use uxide::{headless::Headless, prelude::Route};

use crate::{
    App, Page, TOKIO, Tokio,
    account::{APP, Saved},
    classic::Talk,
    live::State,
};

const PASSWORD_SERVER: &str = "http://localhost:8008";
const OAUTH_SERVER: &str = "http://localhost:8009";

struct Phone(Headless);

impl Phone {
    fn new() -> Self {
        uxide::set_runtime(Tokio);
        let phone = Self(Headless::mount(App));
        assert!(phone.0.reply_native("Secrets.get", None::<String>));
        phone
    }

    /// What the app has put into the secure storage last.
    fn saved(&self) -> String {
        let calls = self.0.native_calls();
        let last = calls.iter().rev().find_map(|call| {
            let set = call.strip_prefix("Secrets.set(")?.strip_suffix(')')?;
            let set: serde_json::Value = serde_json::from_str(set).ok()?;
            set["value"].as_str().map(str::to_owned)
        });
        last.expect("nothing was saved")
    }

    /// The address that the app has opened for signing in.
    fn page(&self) -> String {
        let asked = |app: &Headless| {
            let calls = app.native_calls();
            let call = calls.iter().rev().find_map(|call| {
                call.strip_prefix("SignIn.open(")?
                    .strip_suffix(')')
                    .map(str::to_owned)
            })?;
            let call: serde_json::Value = serde_json::from_str(&call).ok()?;
            call["url"].as_str().map(str::to_owned)
        };
        self.wait("the page of the server", |app| asked(app).is_some());
        asked(&self.0).unwrap()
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
            self.0.reply_native("Notifications.ask", true);
            // Without a device a list has five rows on the screen. The newest are the last.
            if let Some(count) = self.0.list_counts().first() {
                self.0.scroll_list_to(count.saturating_sub(5));
            }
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
    let phone = Phone::sign_in("admin", "admin");
    phone.see("General");
    phone.see("Rust");
}

#[test]
fn searches_the_rooms() {
    let phone = Phone::sign_in("admin", "admin");
    phone.see("General");
    assert!(phone.0.type_text("Search rooms", "gen"));
    phone.wait("only one room", |app| {
        !app.texts().contains(&"Rust".to_owned())
    });
    phone.see("General");
    assert!(phone.0.type_text("Search rooms", "no such room"));
    phone.see("No room with this name");
}

#[test]
fn several_accounts_and_signing_out() {
    let phone = Phone::sign_in("admin", "admin");
    phone.see("General");
    assert!(phone.0.click("Accounts"));
    phone.see("@admin:localhost");
    assert!(phone.0.click("Add an account"));
    let other = Friend::new();
    let id = other.client.user_id().unwrap().to_string();
    phone.password(&other.name, PASSWORD);
    phone.see("No rooms yet");
    assert!(phone.0.click("Accounts"));
    phone.see(&id);
    phone.see("@admin:localhost");
    assert!(phone.0.click(&format!("Sign out {id}")));
    assert!(phone.0.answer_dialog(true));
    phone.wait("one account less", |app| !app.texts().contains(&id));
    phone.wait("the rooms of the other", |app| {
        app.swipe_away_sheet();
        app.texts().contains(&"General".to_owned())
    });
}

#[test]
fn a_wrong_password_is_explained() {
    Phone::sign_in("ala", "wrong").see_dialog("Not signed in: ");
}

#[test]
fn a_server_that_is_none_is_explained() {
    let phone = Phone::new();
    phone.find_server("http://localhost:1");
    phone.see_dialog("No Matrix server answers there");
}

#[test]
fn creates_an_account() {
    let phone = Phone::new();
    phone.find_server(PASSWORD_SERVER);
    phone.wait("the way to an account", |app| {
        app.click("Create an account")
    });
    let name = format!("test-{}", TransactionId::new());
    assert!(phone.0.type_text("New user name", &name));
    assert!(phone.0.type_text("New password", "a-long-dev-password"));
    assert!(
        phone
            .0
            .type_text("Invitation code of the server", "dev-token")
    );
    assert!(phone.0.tap("Create the account"));
    phone.see("No rooms yet");
}

/// Plays the user in the browser: opens a page, fills in its forms, and gives the link of the app
/// that it ends with.
fn browse(page: &str) -> String {
    let jar = std::env::temp_dir().join(TransactionId::new().as_str());
    let curl = |arguments: &[&str]| {
        let mut curl = Command::new("curl");
        curl.arg("-siL").arg("-b").arg(&jar).arg("-c").arg(&jar);
        String::from_utf8(curl.args(arguments).output().unwrap().stdout).unwrap()
    };
    let mut answer = curl(&[page]);
    for _ in 0..3 {
        if let Some((_, back)) = answer.split_once("io.github.k18k.snug:/signed-in?") {
            let end = back.find(['"', '\r']).unwrap();
            return format!("io.github.k18k.snug:/signed-in?{}", &back[..end])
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
    let phone = Phone::new();
    phone.find_server(OAUTH_SERVER);
    phone.wait("the sign-in page", |app| app.tap("Open the sign-in page"));
    let page = phone.page();
    assert!(phone.0.sign_in(&browse(&page)));
    phone.see("No rooms yet");
    assert!(phone.0.click("Accounts"));
    phone.see("@ala:localhost:8009");
}

/// On iOS the app and the program for push messages are two, and the server gives out each token once.
#[test]
fn two_that_share_an_account_share_its_new_tokens() {
    let phone = Phone::new();
    phone.find_server(OAUTH_SERVER);
    phone.wait("the sign-in page", |app| app.tap("Open the sign-in page"));
    let page = phone.page();
    assert!(phone.0.sign_in(&browse(&page)));
    phone.see("No rooms yet");
    let saved = phone.saved();
    let open = |holder: &'static str| {
        let saved: Vec<Saved> = serde_json::from_str(&saved).unwrap();
        let saved = saved.into_iter().next().unwrap();
        TOKIO.block_on(saved.open(holder)).unwrap().0
    };
    let (app, wake) = (open(APP), open("wake"));
    TOKIO.block_on(async {
        for client in [&wake, &app, &wake, &app] {
            client.refresh_access_token().await.unwrap();
            client.whoami().await.unwrap();
        }
        let tokens = |client: &Client| client.session_tokens().unwrap();
        // The second one has not asked for another, but taken what the first one got.
        assert!(tokens(&app) == tokens(&wake));
    });
}

#[test]
fn an_oauth_sign_in_that_was_refused_is_explained() {
    let phone = Phone::new();
    phone.find_server(OAUTH_SERVER);
    phone.wait("the sign-in page", |app| app.tap("Open the sign-in page"));
    let page = phone.page();
    let state = page
        .split("state=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    let back = format!("io.github.k18k.snug:/signed-in?state={state}&error=access_denied");
    assert!(phone.0.sign_in(&back));
    phone.see_dialog("Not signed in: ");
}

#[test]
fn signs_in_with_sso() {
    let phone = Phone::new();
    phone.find_server(PASSWORD_SERVER);
    phone.wait("the button", |app| app.tap("Continue with Test SSO"));
    let page = phone.page();
    let back = browse(&page);
    assert!(phone.0.sign_in(&back), "{back}");
    phone.wait("the rooms", |app| app.click("Accounts"));
}

const PASSWORD: &str = "a-long-dev-password";

/// Another person, who uses matrix-sdk without an app.
struct Friend {
    client: Client,
    name: String,
}

impl Friend {
    /// Makes a new account.
    fn new() -> Self {
        TOKIO.block_on(async {
            let keys = EncryptionSettings {
                auto_enable_cross_signing: true,
                auto_enable_backups: true,
                ..Default::default()
            };
            let client = Client::builder()
                .homeserver_url(PASSWORD_SERVER)
                .with_encryption_settings(keys);
            let client = client.build().await.unwrap();
            let name = format!("friend-{}", TransactionId::new());
            let mut request = register::v3::Request::new();
            request.username = Some(name.clone());
            request.password = Some(PASSWORD.into());
            let asked = client
                .matrix_auth()
                .register(request.clone())
                .await
                .unwrap_err();
            let mut token = RegistrationToken::new("dev-token".into());
            token.session = asked.as_uiaa_response().unwrap().session.clone();
            request.auth = Some(AuthData::RegistrationToken(token));
            client.matrix_auth().register(request).await.unwrap();
            let syncing = client.clone();
            tokio::spawn(async move { syncing.sync(SyncSettings::default()).await });
            Self { client, name }
        })
    }

    /// Opens an encrypted chat with somebody.
    fn chat(&self, with: &UserId) -> Room {
        TOKIO.block_on(self.client.create_dm(with)).unwrap()
    }

    fn say(&self, room: &Room, text: &str) -> OwnedEventId {
        let message = RoomMessageEventContent::text_plain(text);
        TOKIO.block_on(async { room.send(message).await.unwrap().response.event_id })
    }

    /// Waits until this person can read something in the room.
    fn hears(&self, room: &Room, phone: &Phone, wanted: &str) {
        phone.wait(&format!("the friend to hear {wanted}"), |_| {
            let messages = TOKIO.block_on(room.messages(MessagesOptions::backward()));
            let said = messages
                .unwrap()
                .chunk
                .into_iter()
                .find(|said| said.raw().json().get().contains(wanted));
            // Reactions are the one thing that Matrix sends in the open.
            let secret = |said: &TimelineEvent| {
                said.encryption_info().is_some() || said.raw().json().get().contains("m.reaction")
            };
            said.inspect(|said| {
                let event = said.raw().json().get();
                assert!(secret(said), "it was not encrypted: {event}")
            })
            .is_some()
        });
    }
}

/// Somebody with Snug, invited to an encrypted chat with a friend, who has joined it.
fn chatting() -> (Phone, Friend, Room) {
    let (me, friend) = (Friend::new(), Friend::new());
    let phone = Phone::sign_in(&me.name, PASSWORD);
    phone.see("No rooms yet");
    let room = friend.chat(me.client.user_id().unwrap());
    phone.see("invites you");
    assert!(phone.0.select_row(0));
    phone.wait("the question", |app| app.tap("Join"));
    phone.wait("the field", |app| app.type_text("Message", ""));
    (phone, friend, room)
}

#[test]
fn an_encrypted_conversation() {
    let (phone, friend, room) = chatting();
    friend.say(&room, "Tea at five?");
    phone.see("Tea at five?");

    assert!(phone.0.type_text("Message", "Yes, gladly"));
    assert!(phone.0.click("Send"));
    phone.see("Yes, gladly");
    friend.hears(&room, &phone, "Yes, gladly");
}

#[test]
fn replies_reacts_edits_and_deletes() {
    let (phone, friend, room) = chatting();
    friend.say(&room, "Tea at five?");
    phone.see("Tea at five?");
    assert!(phone.0.choose("❤️"));
    phone.see("❤️ 1");
    friend.hears(&room, &phone, "❤️");

    assert!(phone.0.choose("Reply"));
    phone.see("Reply to friend-");
    assert!(phone.0.type_text("Message", "At six"));
    assert!(phone.0.click("Send"));
    friend.hears(&room, &phone, "At six");
    phone.wait("the reply to be sent", |app| {
        !app.texts().contains(&"sending".to_owned())
    });

    assert!(phone.0.choose("Edit"));
    phone.see("Edit the message");
    assert!(phone.0.type_text("Message", "At seven"));
    assert!(phone.0.click("Send"));
    phone.see("At seven");
    phone.see("edited");
    friend.hears(&room, &phone, "At seven");

    assert!(phone.0.choose("Delete"));
    assert!(phone.0.answer_dialog(true));
    phone.see("Message deleted");
}

#[test]
fn makes_a_room_invites_and_leaves() {
    let friend = Friend::new();
    let me = Friend::new();
    let phone = Phone::sign_in(&me.name, PASSWORD);
    phone.see("No rooms yet");
    assert!(phone.0.click("New chat"));
    assert!(phone.0.click("Create a room"));
    phone.see("Messages are encrypted");
    assert!(phone.0.type_text("Name", "Garden"));
    assert!(
        phone
            .0
            .type_text("What is it about? (optional)", "Tomatoes")
    );
    assert!(phone.0.tap("Create the room"));
    phone.wait("the field", |app| app.type_text("Message", ""));
    assert_eq!(phone.0.title().as_deref(), Some("Garden"));

    assert!(phone.0.click("About this room"));
    phone.see("People (1)");
    phone.see("Tomatoes");
    assert!(phone.0.click("Invite"));
    assert!(phone.0.type_text(
        "Name or @name:server",
        friend.client.user_id().unwrap().as_str()
    ));
    phone.wait("the friend", |app| {
        app.click(&friend.name) || app.click("Use this address")
    });
    phone.see("People (2)");
    phone.see("Invited");

    assert!(phone.0.click("Leave the room"));
    assert!(phone.0.answer_dialog(true));
    phone.see("No rooms yet");
}

#[test]
fn joins_a_public_room_and_starts_a_chat() {
    let (me, friend) = (Friend::new(), Friend::new());
    let phone = Phone::sign_in(&me.name, PASSWORD);
    phone.see("No rooms yet");
    let find = "Name, @name:server or #room:server";
    assert!(phone.0.click("New chat"));
    assert!(phone.0.type_text(find, "#rust:localhost"));
    phone.wait("the room", |app| {
        app.click("Rust") || app.click("Use this address")
    });
    phone.wait("the field", |app| app.type_text("Message", ""));
    assert!(phone.0.back());

    assert!(phone.0.click("New chat"));
    assert!(
        phone
            .0
            .type_text(find, friend.client.user_id().unwrap().as_str())
    );
    // An impatient user taps twice.
    phone.wait("the friend", |app| {
        let tap = || app.click(&friend.name) || app.click("Use this address");
        tap() && tap()
    });
    phone.wait("the field", |app| app.type_text("Message", "Hello"));
    assert!(phone.0.click("Send"));
    phone.see("Hello");
    phone.wait("the invitation", |_| {
        !friend.client.invited_rooms().is_empty()
    });
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(friend.client.invited_rooms().len(), 1);
}

#[test]
fn finds_the_public_rooms_of_a_server_and_what_a_link_is_about() {
    let (me, friend) = (Friend::new(), Friend::new());
    let mut club = create_room::v3::Request::new();
    club.name = Some(format!("Club of {}", friend.name));
    club.visibility = Visibility::Public;
    club.preset = Some(create_room::v3::RoomPreset::PublicChat);
    TOKIO.block_on(friend.client.create_room(club)).unwrap();
    let phone = Phone::sign_in(&me.name, PASSWORD);
    phone.see("No rooms yet");
    assert!(phone.0.click("New chat"));
    assert!(phone.0.click("Public rooms of another server"));
    // The test server talks to no other, so it is asked about itself.
    let server = "Server with public rooms, such as matrix.org";
    assert!(phone.0.type_text(server, "localhost"));
    // Other tests have left theirs there, and only some rows fit on the screen.
    let club = format!("Club of {}", friend.name);
    assert!(
        phone
            .0
            .type_text("Name, @name:server or #room:server", &club)
    );
    phone.wait("the room", |app| app.click(&club));
    phone.wait("the field", |app| {
        app.type_text("Message", "Look: http://element-call:8080/")
    });
    assert!(phone.0.click("Send"));
    phone.see("Element Call");
}

#[test]
fn sends_a_picture() {
    let (phone, friend, room) = chatting();
    let picture = std::path::absolute("assets/icon.png").unwrap();
    assert!(phone.0.type_text("Message", "Our **new** icon"));
    assert!(phone.0.choose("Photo"));
    let picked = serde_json::json!({
        "url": format!("file://{}", picture.display()), "name": "icon.png", "mime": "image/png",
        "size": picture.metadata().unwrap().len(),
    });
    assert!(phone.0.reply_native("Files.pickPhoto", picked));
    phone.wait("the picture", |app| {
        app.images()
            .iter()
            .any(|image| image.starts_with("file://"))
    });
    friend.hears(&room, &phone, "\"w\":1024");
    friend.hears(&room, &phone, "\"body\":\"Our **new** icon\"");
    // What was written has gone along.
    phone.see("Our new icon");
    assert!(!phone.0.click("Send"));
}

/// Somebody whose other device has a chat from before Snug, and Snug beside it, not confirmed yet.
fn second_device() -> (Phone, Friend, Friend) {
    let (me, friend) = (Friend::new(), Friend::new());
    let room = me.chat(friend.client.user_id().unwrap());
    me.say(&room, "From before");
    let phone = Phone::sign_in(&me.name, PASSWORD);
    phone.see("Is this you?");
    (phone, me, friend)
}

#[test]
fn makes_a_recovery_key() {
    let phone = Phone::new();
    phone.find_server(PASSWORD_SERVER);
    phone.wait("the way to an account", |app| {
        app.click("Create an account")
    });
    let name = format!("test-{}", TransactionId::new());
    assert!(phone.0.type_text("New user name", &name));
    assert!(phone.0.type_text("New password", PASSWORD));
    assert!(
        phone
            .0
            .type_text("Invitation code of the server", "dev-token")
    );
    assert!(phone.0.tap("Create the account"));
    phone.see("Keep your messages");
    assert!(phone.0.tap("Keep your messages"));
    phone.wait("the button", |app| app.tap("Make a recovery key"));
    phone.see("This is shown only once");
    assert!(phone.0.tap("Copy"));
    assert!(phone.0.clipboard().is_some_and(|key| key.len() > 40));
    assert!(phone.0.click("I have saved it"));
    phone.see("This device is confirmed");
    assert!(phone.0.back());
    phone.wait("no banner", |app| {
        !app.texts().contains(&"Keep your messages".to_owned())
    });
}

#[test]
fn the_recovery_key_opens_old_messages() {
    let (phone, me, _) = second_device();
    let recovery = me.client.encryption().recovery();
    let key = TOKIO.block_on(async {
        recovery
            .enable()
            .wait_for_backups_to_upload()
            .await
            .unwrap()
    });
    assert!(phone.0.tap("Is this you?"));
    phone.wait("the way with a key", |app| {
        app.tap("Enter the recovery key")
    });
    assert!(phone.0.type_text("Recovery key", &key));
    assert!(phone.0.tap("Continue"));
    phone.see("This device is confirmed");
    assert!(phone.0.back());
    assert!(phone.0.select_row(0));
    phone.wait("the message itself", |app| {
        app.texts().contains(&"From before".to_owned())
    });
}

#[test]
fn two_devices_compare_emojis() {
    let (phone, me, _) = second_device();
    let client = me.client.clone();
    // The other device accepts, and says that the emojis are the same.
    let other = TOKIO.spawn(async move {
        let request = Box::pin(crate::verification::requests(&client))
            .next()
            .await
            .unwrap();
        request.accept().await.unwrap();
        let mut changes = request.changes();
        let sas = loop {
            if let VerificationRequestState::Transitioned {
                verification: Verification::SasV1(sas),
            } = changes.next().await.unwrap()
            {
                break sas;
            }
        };
        sas.accept().await.unwrap();
        let mut changes = sas.changes();
        while let Some(state) = changes.next().await {
            match state {
                SasState::KeysExchanged { .. } => sas.confirm().await.unwrap(),
                SasState::Done { .. } => return,
                _ => {}
            }
        }
    });
    // A device ignores the requests of one that it has not heard of yet.
    let known = me.client.clone();
    phone.wait("the other device to know this one", |_| {
        let user = known.user_id().unwrap();
        let devices = TOKIO.block_on(known.encryption().get_user_devices(user));
        devices.unwrap().devices().count() == 2
    });
    assert!(phone.0.tap("Is this you?"));
    phone.wait("the way with a device", |app| app.tap("Use another device"));
    phone.see("show the same");
    assert!(phone.0.tap("They are the same"));
    phone.see("Confirmed");
    let other =
        TOKIO.block_on(async { tokio::time::timeout(Duration::from_secs(20), other).await });
    other.expect("the other device was never done").unwrap();
    assert!(phone.0.tap("Done"));
    phone.wait("the device to be confirmed", |app| {
        !app.texts()
            .iter()
            .any(|text| text.contains("Confirm that this"))
    });
}

#[test]
fn starts_again_with_new_keys() {
    let (phone, ..) = second_device();
    assert!(phone.0.tap("Is this you?"));
    phone.wait("the last way", |app| app.click("I have neither"));
    assert!(phone.0.answer_dialog(true));
    assert!(phone.0.type_text("Password", PASSWORD));
    assert!(phone.0.tap("Make new keys"));
    phone.see("With a recovery key");
}

#[test]
fn notifies_of_a_message_and_opens_its_room() {
    let (phone, friend, room) = chatting();
    assert!(phone.0.back());
    friend.say(&room, "Are you there?");
    let notified = |app: &Headless| {
        let calls = app.native_calls();
        calls
            .into_iter()
            .find(|call| call.starts_with("Notifications.show") && call.contains("Are you there?"))
    };
    phone.wait("the notification", |app| notified(app).is_some());

    let link = notified(&phone.0).unwrap();
    let link = link
        .split_once("\"link\":\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap()
        .to_owned();
    assert!(phone.0.open_link(&link));
    phone.see("Are you there?");
    assert_eq!(phone.0.address(), link);
}

#[test]
fn answers_a_call_of_an_older_client() {
    let (phone, friend, room) = chatting();
    phone.wait("the friend to see who is there", |_| {
        room.joined_members_count() == 2
    });
    let talk = TOKIO
        .block_on(Talk::start(&room, None, false))
        .unwrap_or_else(|error| panic!("{} did not call: {error}", friend.name));
    phone.see("started a call");
    let members = TOKIO.block_on(room.joined_user_ids()).unwrap();
    let phone_user = members.iter().find(|user| *user != room.own_user_id());
    let phone_user = phone_user.unwrap();
    // The phone rings, and opens this after the answer.
    let page = Page::Call {
        user: phone_user.to_string(),
        room: room.room_id().to_string(),
        kind: "voice".into(),
    };
    phone.0.open_link(&page.address().to_string());
    phone.wait("the microphone", |app| {
        app.reply_native("Sound.start", serde_json::Value::Null)
    });
    phone.see("0:0");
    phone.wait("the friend to be in the call", |_| {
        matches!(*talk.state.borrow(), State::Talking { .. })
    });
    TOKIO.block_on(talk.hang_up());
    phone.see("The call has ended");
}

#[test]
fn joins_a_call_and_hangs_up() {
    let (phone, friend, room) = chatting();
    // The friend is in a call.
    let (user, device) = (
        friend.client.user_id().unwrap(),
        friend.client.device_id().unwrap(),
    );
    let member = serde_json::json!({
        "application": "m.call", "call_id": "", "scope": "m.room", "device_id": device,
        "expires": 14_400_000,
        "focus_active": { "type": "livekit", "focus_selection": "oldest_membership" },
        "foci_preferred": [],
    });
    let key = format!("_{user}_{device}");
    TOKIO.block_on(async {
        let kind = "org.matrix.msc3401.call.member";
        room.send_state_event_raw(kind, &key, member).await.unwrap();
    });
    phone.see("A call is going on");
    // Only for two people.
    phone.wait("the button for a voice call", |app| {
        app.header_actions().contains(&"Voice call".to_owned())
    });
    assert!(phone.0.tap("Join"));

    phone.wait("the microphone", |app| {
        app.reply_native("Sound.start", serde_json::Value::Null)
    });
    let is_in = |wanted: bool| {
        let own = phone.0.texts().iter().any(|text| text.contains("0:0"));
        own == wanted
    };
    phone.wait("the call", |_| is_in(true));
    assert!(phone.0.tap("Mute"));
    phone.wait("the button to speak again", |app| app.tap("Unmute"));
    // The call goes on without its screen.
    assert!(phone.0.back());
    phone.see("Your call");
    assert!(phone.0.tap("Your call"));
    assert!(phone.0.tap("Hang up"));
    phone.see("A call is going on");
}

#[test]
fn formats_mentions_threads_and_pins() {
    let (phone, friend, room) = chatting();
    // The list of members comes with the first look at the room.
    phone.wait("the suggestion", |app| {
        app.type_text("Message", "") && app.type_text("Message", "**Tea**, @friend-") && {
            app.advance(100);
            app.labels()
                .iter()
                .any(|label| label.starts_with("Mention friend-"))
        }
    });
    let labels = phone.0.labels();
    let mention = labels
        .iter()
        .find(|label| label.starts_with("Mention "))
        .unwrap();
    assert!(phone.0.tap(mention));
    assert!(phone.0.click("Send"));
    friend.hears(&room, &phone, "<strong>Tea</strong>");
    friend.hears(&room, &phone, "https://matrix.to/#/@friend-");
    friend.hears(&room, &phone, "m.mentions");
    phone.wait("the message to be sent", |app| {
        !app.texts().contains(&"sending".to_owned())
    });

    assert!(phone.0.choose("Pin"));
    phone.wait("the pin", |_| {
        room.pinned_event_ids()
            .is_some_and(|pinned| pinned.len() == 1)
    });

    assert!(phone.0.choose("Reply in a thread"));
    phone.wait("the field", |app| app.type_text("Message", "With milk"));
    assert!(phone.0.click("Send"));
    friend.hears(&room, &phone, "m.thread");
    assert!(phone.0.back());
    phone.wait("the way to the thread", |app| {
        app.buttons().contains(&"1 reply in the thread".to_owned())
    });

    assert!(phone.0.click("About this room"));
    phone.wait("the button", |app| app.click("Pinned messages"));
    phone.see("Tea");
}

#[test]
fn a_poll_with_a_vote() {
    let (phone, friend, room) = chatting();
    assert!(phone.0.choose("Poll"));
    assert!(phone.0.type_text("Question", "Tea or milk?"));
    assert!(phone.0.type_text("Answer 1", "Tea"));
    assert!(phone.0.type_text("Answer 2", "Milk"));
    assert!(phone.0.tap("Ask"));
    phone.see("Tea or milk?");
    friend.hears(&room, &phone, "Tea or milk?");
    phone.wait("the poll to be sent", |app| {
        !app.texts().contains(&"sending".to_owned())
    });
    assert!(phone.0.tap("Tea"));
    phone.see("1 votes");
    // The rights of the room name this kind of event too, so look for its content.
    friend.hears(&room, &phone, "poll.response\":{\"answers");
    phone.wait("the end", |app| app.click("End the poll"));
    assert!(phone.0.answer_dialog(true));
    phone.see("Ended");
}

#[test]
fn finds_an_encrypted_message() {
    let (phone, friend, room) = chatting();
    friend.say(&room, "The key is under the flowerpot");
    phone.see("flowerpot");
    assert!(phone.0.click("About this room"));
    phone.wait("the button", |app| app.click("Search"));
    phone.wait("the hit", |app| {
        app.type_text("Search messages", "") && app.type_text("Search messages", "flowerpot") && {
            app.advance(500);
            std::thread::sleep(Duration::from_millis(200));
            app.advance(100);
            app.texts()
                .iter()
                .any(|text| text.contains("under the flowerpot"))
        }
    });
    assert!(phone.0.tap("The key is under the flowerpot"));
    phone.see("The key is under the flowerpot");
}

#[test]
fn looks_after_a_room() {
    let (phone, _friend, room) = chatting();
    assert!(phone.0.click("About this room"));
    phone.wait("the rights", |app| app.click("Who can join and read"));
    assert!(phone.0.choose("Anybody can ask to join"));
    assert!(phone.0.tap("Save"));
    phone.wait("the rule", |_| {
        matches!(
            room.join_rule(),
            Some(matrix_sdk::ruma::room::JoinRule::Knock)
        )
    });
    phone.see("Leave the room");

    // A third person asks, and is let in.
    let guest = Friend::new();
    let id = room.room_id().to_owned();
    TOKIO
        .block_on(guest.client.knock(id.clone().into(), None, Vec::new()))
        .unwrap();
    phone.see("Asks to join");
    assert!(phone.0.choose("Let them in"));
    phone.wait("the invitation", |_| {
        !guest.client.invited_rooms().is_empty()
    });
}

#[test]
fn makes_a_space_and_sorts_the_rooms() {
    let (phone, ..) = chatting();
    assert!(phone.0.back());
    assert!(phone.0.click("New chat"));
    assert!(phone.0.click("Create a space"));
    assert!(phone.0.type_text("Name", "Family"));
    assert!(phone.0.tap("Create the space"));
    phone.wait("the space in the menu", |app| app.choose("Family"));
    phone.see("Nothing here");

    assert!(phone.0.choose("All rooms"));
    phone.see("Friend".to_lowercase().as_str());
    assert!(phone.0.choose("Favourite"));
    assert!(phone.0.choose("Favourites"));
    phone.see("friend-");
    assert!(phone.0.choose("Low priority"));
}

#[test]
fn looks_after_the_account() {
    let me = Friend::new();
    let phone = Phone::sign_in(&me.name, PASSWORD);
    phone.see("No rooms yet");
    assert!(phone.0.click("Accounts"));
    phone.wait("the settings", |app| app.click("Settings"));
    phone.wait("the name", |app| app.type_text("Your name", "Ada"));
    assert!(phone.0.tap("Save the name"));
    phone.wait("the new name on the server", |_| {
        let name = TOKIO.block_on(me.client.account().get_display_name());
        name.unwrap().as_deref() == Some("Ada")
    });

    // The other session of the same account is ended from here.
    phone.wait("the button", |app| app.tap("Devices"));
    phone.see("this device");
    let other = me.client.device_id().unwrap().to_string();
    let texts = phone.0.texts();
    assert!(
        texts.iter().any(|text| text.contains("onfirmed")),
        "{texts:?}"
    );
    assert!(phone.0.tap(&other));
    assert!(phone.0.type_text("Your password", PASSWORD));
    assert!(phone.0.click("Sign it out"));
    phone.wait("one device", |app| !app.texts().contains(&other));

    assert!(phone.0.back());
    phone.wait("the button", |app| app.tap("Change the password"));
    assert!(phone.0.type_text("The password you have", PASSWORD));
    assert!(phone.0.type_text("A new password", "another-dev-password"));
    assert!(phone.0.tap("Change the password"));
    phone.see("Devices");

    phone.wait("the button", |app| app.tap("Notifications"));
    assert!(phone.0.type_text("A word", "tea"));
    assert!(phone.0.tap("Add the word"));
    phone.see("tea");
    assert_eq!(phone.0.errors(), Vec::<String>::new());
}
