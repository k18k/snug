//! Starting something new: a chat with a person, a public room, or a room of one's own.

use matrix_sdk::{
    Room,
    ruma::{
        api::client::room::{
            Visibility,
            create_room::{
                RoomPowerLevelsContentOverride,
                v3::{Request, RoomPreset},
            },
        },
        events::{InitialStateEvent, StateEventType, room::encryption::RoomEncryptionEventContent},
        int,
        serde::Raw,
    },
};
use uxide::prelude::*;

use crate::{
    account::Account,
    action::run,
    error::Error,
    people::{Address, Finder, Scope},
    room,
    spaces::NewSpace,
    ui::{Field, FieldKind, Form, MainButton, Note, size, space},
};

#[component]
pub fn NewChat(account: Account) -> impl IntoView {
    let client = account.client.clone();
    let account = stored(account);
    let busy = signal(false);
    let pick = move |address: Address| {
        go(busy, account.get(), async move {
            let client = account.get().client;
            match address {
                Address::Person(user) => room::direct(&client, &user).await,
                Address::Room(room, server) => {
                    let servers: Vec<_> = server.into_iter().collect();
                    Ok(client.join_room_by_id_or_alias(&room, &servers).await?)
                }
            }
        })
    };
    ux! {
        Form {
            Finder { client: client, scope: Scope::PeopleAndRooms, on_pick: pick }
            Button {
                on_click: move || push("New room", move || ux! {
                    NewRoom { account: account.get() }
                }),
                "Create a room"
            }
            Button {
                on_click: move || push("New space", move || ux! {
                    NewSpace { client: account.get().client }
                }),
                "Create a space"
            }
        }
    }
}

#[component]
fn NewRoom(account: Account) -> impl IntoView {
    let (name, topic) = (signal(String::new()), signal(String::new()));
    let public = signal(false);
    let busy = signal(false);
    let account = stored(account);
    let create = move || {
        let wanted = name.get().trim().to_owned();
        if wanted.is_empty() {
            return alert("The room needs a name", "Others see it in their list.");
        }
        go(busy, account.get(), async move {
            let mut request = Request::new();
            request.name = Some(wanted);
            request.topic = Some(topic.get()).filter(|topic| !topic.trim().is_empty());
            // Calls are kept in the state of the room, which only its owners could change.
            let mut levels = RoomPowerLevelsContentOverride::new();
            levels
                .events
                .insert(StateEventType::CallMember.into(), int!(0));
            request.power_level_content_override = Some(Raw::new(&levels)?);
            if public.get() {
                request.preset = Some(RoomPreset::PublicChat);
                request.visibility = Visibility::Public;
            } else {
                request.preset = Some(RoomPreset::PrivateChat);
                let encryption = RoomEncryptionEventContent::with_recommended_defaults();
                request.initial_state =
                    vec![InitialStateEvent::with_empty_state_key(encryption).to_raw_any()];
            }
            Ok(account.get().client.create_room(request).await?)
        });
    };
    ux! {
        Form {
            Field { label: "Name", value: name, kind: FieldKind::Text }
            Field { label: "What is it about? (optional)", value: topic, kind: FieldKind::Text }
            Row {
                align: Align::Center,
                gap: space::M,
                Text { grow: 1, font_size: size::BODY, "Anybody can find it and join" }
                Switch { value: public, label: "Anybody can find it and join" }
            }
            if public.get() {
                Note { text: "Messages in a public room are not encrypted." }
            } else {
                Note { text: "Only people who are invited can join. Messages are encrypted." }
            }
            MainButton { text: "Create the room", busy: busy, on_click: create }
        }
    }
}

/// Opens the room once it is there, in place of the screens that led to it.
fn go(
    busy: Signal<bool>,
    account: Account,
    room: impl Future<Output = Result<Room, Error>> + 'static,
) {
    run(busy, "That did not work", async move {
        let room = room.await?;
        pop_to_root();
        room::open(&account, &room);
        Ok(())
    });
}
