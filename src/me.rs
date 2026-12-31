//! The account of the user: profile, devices, notifications, ignored people, password and keys.

use matrix_sdk::{
    Client,
    notification_settings::{IsEncrypted, IsOneToOne, RoomNotificationMode},
    ruma::{
        OwnedDeviceId, OwnedMxcUri, OwnedUserId,
        api::client::discovery::get_authorization_server_metadata::v1::AccountManagementActionData,
        events::ignored_user_list::IgnoredUserListEventContent,
    },
};
use uxide::prelude::*;

use crate::{
    account::Account,
    action::run,
    describe,
    error::{Error, explain},
    media::Avatar,
    security::Security,
    ui::{Card, Entry, Field, FieldKind, Form, MainButton, Note, size, space},
    uiaa,
};

const PROBLEM: &str = "That did not work";

/// Everything about one account.
#[component]
pub fn Me(account: Account) -> impl IntoView {
    let id = account.user_id.to_string();
    let name = signal(account.user_id.localpart().to_owned());
    let picture = signal(None::<OwnedMxcUri>);
    let busy = signal(false);
    let client = account.client.clone();
    let by_password = client.matrix_auth().logged_in();
    let shown = client.clone();
    let from = client.clone();
    spawn(async move {
        let me = from.account();
        if let Ok(Some(own)) = me.get_display_name().await {
            name.set(own);
        }
        picture.set(me.get_avatar_url().await.ok().flatten());
    });
    let client = stored(client);
    let save = move || {
        run(busy, "Your name was not changed", async move {
            client
                .get()
                .account()
                .set_display_name(Some(name.get().trim()))
                .await?;
            Ok(())
        });
    };
    let change = move |file: PickedFile| {
        run(busy, "Your picture was not changed", async move {
            let bytes = std::fs::read(crate::composer::path(&file)?)?;
            let url = client
                .get()
                .account()
                .upload_avatar(&file.mime.parse()?, bytes)
                .await?;
            picture.set(Some(url));
            Ok(())
        });
    };
    let remove = move || {
        run(busy, "Your picture was not removed", async move {
            client.get().account().set_avatar_url(None).await?;
            picture.set(None);
            Ok(())
        });
    };
    ux! {
        Form {
            View {
                align: Align::Center,
                gap: space::S,
                Avatar { client: shown, name: name, picture: picture, size: 72 }
                Text {
                    font_size: size::SMALL,
                    color: Color::SecondaryText,
                    selectable: true,
                    "{id}"
                }
                Button { on_click: move || pick_photo(change), "Change the picture" }
                if picture.with(Option::is_some) {
                    Button { on_click: remove, "Remove the picture" }
                }
            }
            Field { label: "Your name", value: name, kind: FieldKind::Name }
            MainButton { text: "Save the name", busy: busy, on_click: save }
            Card {
                Entry {
                    text: "Security and recovery key",
                    detail: "",
                    opens: true,
                    on_click: move || push("Security", move || ux! {
                        Security { client: client.get() }
                    }),
                }
                Entry {
                    text: "Devices",
                    detail: "",
                    opens: true,
                    on_click: move || push("Devices", move || ux! {
                        Devices { client: client.get() }
                    }),
                }
                Entry {
                    text: "Notifications",
                    detail: "",
                    opens: true,
                    on_click: move || push("Notifications", move || ux! {
                        Rules { client: client.get() }
                    }),
                }
                Entry {
                    text: "Ignored people",
                    detail: "",
                    opens: true,
                    on_click: move || push("Ignored people", move || ux! {
                        Ignored { client: client.get() }
                    }),
                }
                Entry {
                    text: "Encryption keys as a file",
                    detail: "",
                    opens: true,
                    on_click: move || push("Encryption keys", move || ux! {
                        Keys { client: client.get() }
                    }),
                }
                if by_password {
                    Entry {
                        text: "Change the password",
                        detail: "",
                        opens: true,
                        on_click: move || push("Password", move || ux! {
                            Password { client: client.get() }
                        }),
                    }
                    Entry {
                        text: "Close the account",
                        detail: "",
                        opens: true,
                        on_click: move || push("Close the account", move || ux! {
                            Close { client: client.get() }
                        }),
                    }
                } else {
                    Entry {
                        text: "Close the account",
                        detail: "",
                        opens: true,
                        on_click: move || {
                            manage(client.get(), AccountManagementActionData::AccountDeactivate)
                        },
                    }
                }
            }
        }
    }
}

/// With OAuth the account is looked after on a page of the server.
fn manage(client: Client, action: AccountManagementActionData<'static>) {
    spawn(async move {
        let page = client.oauth().cached_server_metadata().await;
        let page = page
            .ok()
            .and_then(|server| server.account_management_url_with_action(action));
        match page {
            Some(page) => open_url(page.as_str()),
            None => alert(PROBLEM, "Your server has no page for this."),
        }
    });
}

#[derive(Clone, PartialEq)]
struct Device {
    id: OwnedDeviceId,
    name: String,
    detail: String,
    own: bool,
}

#[component]
fn Devices(client: Client) -> impl IntoView {
    let devices = signal(Load::<Vec<Device>>::Loading);
    let client = stored(client);
    let load = move || {
        spawn(async move {
            devices.set(match list(&client.get()).await {
                Ok(all) => Load::Ready(all),
                Err(error) => Load::Failed(explain(&error)),
            });
        });
    };
    load();
    on_return(load);
    ux! {
        Form {
            Note {
                text: "Everywhere you are signed in. End what you do not know, and then change your password.",
            }
            match devices.get() {
                Load::Loading => { Spinner { label: "Loading your devices" } }
                Load::Failed(error) => { Note { text: error } }
                Load::Ready(devices) => {
                    Card {
                        for device in devices.clone() {
                            Entry {
                                text: device.name.clone(),
                                detail: device.detail.clone(),
                                opens: true,
                                on_click: {
                                    let device = device.clone();
                                    move || {
                                        let device = device.clone();
                                        push("Device", move || ux! {
                                            OneDevice {
                                                client: client.get(),
                                                device: device.clone(),
                                            }
                                        });
                                    }
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

async fn list(client: &Client) -> Result<Vec<Device>, Error> {
    let user = client.user_id().ok_or("Sign in first.")?;
    let known = client.encryption().get_user_devices(user).await?;
    let mut all = client.devices().await?.devices;
    all.sort_by_key(|device| std::cmp::Reverse(device.last_seen_ts));
    Ok(all
        .into_iter()
        .map(|device| {
            let own = client.device_id() == Some(&device.device_id);
            let confirmed = known
                .get(&device.device_id)
                .is_some_and(|device| device.is_verified_with_cross_signing());
            let mut detail = vec![
                if confirmed {
                    "Confirmed"
                } else {
                    "Not confirmed"
                }
                .to_owned(),
            ];
            if own {
                detail.push("this device".into());
            } else if let Some(seen) = device.last_seen_ts {
                detail.push(format!("last seen {}", describe::when(seen)));
            }
            Device {
                name: device
                    .display_name
                    .unwrap_or_else(|| device.device_id.to_string()),
                id: device.device_id,
                detail: detail.join(" · "),
                own,
            }
        })
        .collect())
}

#[component]
fn OneDevice(client: Client, device: Device) -> impl IntoView {
    let name = signal(device.name.clone());
    let password = signal(String::new());
    let busy = signal(false);
    let own = device.own;
    let by_password = client.matrix_auth().logged_in();
    let here = stored((client, device.id));
    let rename = move || {
        run(busy, "The name was not changed", async move {
            let (client, id) = here.get();
            client.rename_device(&id, name.get().trim()).await?;
            pop();
            Ok(())
        });
    };
    let end = move || {
        let (client, id) = here.get();
        if !by_password {
            // There a page of the server ends sessions.
            return manage(client, AccountManagementActionData::DevicesList);
        }
        run(busy, "It is still signed in", async move {
            let ids = [id];
            uiaa::with_password(&client, &password.get(), async |auth| {
                Ok(client.delete_devices(&ids, auth).await?)
            })
            .await?;
            pop();
            Ok(())
        });
    };
    ux! {
        Form {
            Field { label: "Name of the device", value: name, kind: FieldKind::Text }
            MainButton { text: "Save the name", busy: busy, on_click: rename }
            if !own {
                if by_password {
                    Field { label: "Your password", value: password, kind: FieldKind::Password }
                }
                Button { disabled: move || busy.get(), on_click: end, "Sign it out" }
            }
        }
    }
}

/// When the account may disturb: for people, for rooms, and for words.
#[component]
fn Rules(client: Client) -> impl IntoView {
    let people = signal(RoomNotificationMode::AllMessages);
    let rooms = signal(RoomNotificationMode::AllMessages);
    let words = signal(Vec::<String>::new());
    let new = signal(String::new());
    let busy = signal(false);
    let client = stored(client);
    let load = move || {
        spawn(async move {
            let settings = client.get().notification_settings().await;
            let mode = async |one: IsOneToOne| {
                settings
                    .get_default_room_notification_mode(IsEncrypted::Yes, one)
                    .await
            };
            people.set(mode(IsOneToOne::Yes).await);
            rooms.set(mode(IsOneToOne::No).await);
            words.set(settings.enabled_keywords().await.into_iter().collect());
        });
    };
    load();
    let save = move |one: fn() -> IsOneToOne, mode: RoomNotificationMode| {
        run(busy, PROBLEM, async move {
            let settings = client.get().notification_settings().await;
            for encrypted in [IsEncrypted::Yes, IsEncrypted::No] {
                settings
                    .set_default_room_notification_mode(encrypted, one(), mode)
                    .await?;
            }
            Ok(())
        });
    };
    let add = move || {
        let word = new.get().trim().to_owned();
        if word.is_empty() {
            return;
        }
        run(busy, PROBLEM, async move {
            client
                .get()
                .notification_settings()
                .await
                .add_keyword(word.clone())
                .await?;
            words.update(|words| words.push(word));
            new.set(String::new());
            Ok(())
        });
    };
    let remove = move |word: String| {
        run(busy, PROBLEM, async move {
            client
                .get()
                .notification_settings()
                .await
                .remove_keyword(&word)
                .await?;
            words.update(|words| words.retain(|other| *other != word));
            Ok(())
        });
    };
    ux! {
        Form {
            Mode {
                text: "Chats with one person",
                mode: people,
                on_pick: move || save(|| IsOneToOne::Yes, people.get()),
            }
            Mode {
                text: "Rooms",
                mode: rooms,
                on_pick: move || save(|| IsOneToOne::No, rooms.get()),
            }
            Note { text: "A room can have its own choice, in \"About this room\"." }
            Text { font_size: size::BODY, weight: Weight::Semibold, "Words that always notify you" }
            for word in words.get() {
                Row {
                    align: Align::Center,
                    Text { grow: 1, font_size: size::BODY, text: word.clone() }
                    IconButton {
                        icon: icons::CLOSE,
                        label: format!("Remove {word}"),
                        size: 20,
                        on_click: {
                            let word = word.clone();
                            move || remove(word.clone())
                        },
                    }
                }
            }
            Field { label: "A word", value: new, kind: FieldKind::Text }
            MainButton { text: "Add the word", busy: busy, on_click: add }
        }
    }
}

#[component]
fn Mode(text: &'static str, mode: Signal<RoomNotificationMode>, on_pick: Handler) -> impl IntoView {
    let options = [
        (RoomNotificationMode::AllMessages, "Every message"),
        (
            RoomNotificationMode::MentionsAndKeywordsOnly,
            "When somebody mentions you",
        ),
    ];
    let on_pick = stored(on_pick);
    let items = move || {
        options.map(|(option, name)| {
            MenuItem::new(name, move || {
                mode.set(option);
                on_pick.get().run();
            })
            .checked(mode.get() == option)
        })
    };
    ux! {
        Row {
            menu: items,
            align: Align::Center,
            gap: space::S,
            Text { grow: 1, font_size: size::BODY, "{text}" }
            Text {
                font_size: size::BODY,
                color: Color::SecondaryText,
                text: move || {
                    options
                        .iter()
                        .find(|(option, _)| *option == mode.get())
                        .map_or("Never", |(_, name)| name)
                },
            }
        }
    }
}

#[component]
fn Ignored(client: Client) -> impl IntoView {
    let people = signal(Vec::<OwnedUserId>::new());
    let busy = signal(false);
    let from = client.clone();
    spawn(async move {
        let list = from
            .account()
            .account_data::<IgnoredUserListEventContent>()
            .await;
        let list = list.ok().flatten().and_then(|list| list.deserialize().ok());
        people.set(
            list.map(|list| list.ignored_users.into_keys().collect())
                .unwrap_or_default(),
        );
    });
    let client = stored(client);
    let end = move |user: OwnedUserId| {
        run(busy, PROBLEM, async move {
            client.get().account().unignore_user(&user).await?;
            people.update(|people| people.retain(|other| *other != user));
            Ok(())
        });
    };
    ux! {
        Form {
            Note { text: "You see no messages and invitations of these people. They are not told." }
            for user in people.get() {
                Row {
                    align: Align::Center,
                    gap: space::S,
                    Text { grow: 1, font_size: size::BODY, text: user.to_string() }
                    Button {
                        on_click: {
                            let user = user.clone();
                            move || end(user.clone())
                        },
                        "Stop ignoring"
                    }
                }
            }
            if people.with(Vec::is_empty) { Note { text: "Nobody." } }
        }
    }
}

/// The keys of all messages in a file, as Element makes it too.
#[component]
fn Keys(client: Client) -> impl IntoView {
    let phrase = signal(String::new());
    let busy = signal(false);
    let client = stored(client);
    let save = move || {
        if phrase.with(|phrase| phrase.trim().len() < 8) {
            return alert(
                "Not yet",
                "Choose a passphrase of at least 8 letters. Without it nobody can use the file.",
            );
        }
        run(busy, "The keys were not saved", async move {
            const NAME: &str = "snug-keys.txt";
            let path = uxide::cache_dir()
                .ok_or("This device has no place for files.")?
                .join(NAME);
            client
                .get()
                .encryption()
                .export_room_keys(path.clone(), phrase.get().trim(), |_| true)
                .await?;
            let keys = std::fs::read(&path)?;
            std::fs::remove_file(&path)?;
            share_file(NAME, "text/plain", keys);
            Ok(())
        });
    };
    let read = move |file: PickedFile| {
        run(busy, "The keys were not read", async move {
            let path = crate::composer::path(&file)?;
            let result = client
                .get()
                .encryption()
                .import_room_keys(path, phrase.get().trim())
                .await?;
            alert(
                "Done",
                &format!(
                    "{} new keys of {}.",
                    result.imported_count, result.total_count
                ),
            );
            Ok(())
        });
    };
    ux! {
        Form {
            Note {
                text: "Whoever has this file and its passphrase can read your messages. A recovery key does the same with less work.",
            }
            Field { label: "Passphrase of the file", value: phrase, kind: FieldKind::Password }
            MainButton { text: "Save my keys", busy: busy, on_click: save }
            Button {
                disabled: move || busy.get(),
                on_click: move || pick_file(read),
                "Read keys from a file"
            }
        }
    }
}

#[component]
fn Password(client: Client) -> impl IntoView {
    let (old, new) = (signal(String::new()), signal(String::new()));
    let busy = signal(false);
    let client = stored(client);
    let change = move || {
        run(busy, "The password is still the old one", async move {
            let client = client.get();
            let wanted = new.get();
            uiaa::with_password(&client, &old.get(), async |auth| {
                client.account().change_password(&wanted, auth).await
            })
            .await?;
            pop();
            Ok(())
        });
    };
    ux! {
        Form {
            Field { label: "The password you have", value: old, kind: FieldKind::Password }
            Field { label: "A new password", value: new, kind: FieldKind::NewPassword }
            Note { text: "Your server may sign out your other devices." }
            MainButton { text: "Change the password", busy: busy, on_click: change }
        }
    }
}

#[component]
fn Close(client: Client) -> impl IntoView {
    let password = signal(String::new());
    let erase = signal(false);
    let busy = signal(false);
    let client = stored(client);
    let close = move || {
        confirm(
            "Close the account for ever?",
            "Nobody can open it again, and its name stays taken.",
            move || {
                run(busy, "The account is still there", async move {
                    let client = client.get();
                    uiaa::with_password(&client, &password.get(), async |auth| {
                        client.account().deactivate(None, auth, erase.get()).await
                    })
                    .await?;
                    Ok(())
                });
            },
        );
    };
    ux! {
        Form {
            Note {
                text: "You leave all rooms, and nobody can sign in here any more. This cannot be taken back.",
            }
            Row {
                align: Align::Center,
                gap: space::M,
                Text {
                    grow: 1,
                    font_size: size::BODY,
                    "Ask the servers to hide my messages from people who join later"
                }
                Switch { value: erase, label: "Hide my messages" }
            }
            Field { label: "Your password", value: password, kind: FieldKind::Password }
            MainButton { text: "Close the account", busy: busy, on_click: close }
        }
    }
}
