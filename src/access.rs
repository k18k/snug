//! Who may come into a room and read it, and how it is found.

use matrix_sdk::{
    Room,
    ruma::{
        OwnedRoomAliasId, RoomAliasId, api::client::room::Visibility,
        events::room::history_visibility::HistoryVisibility, room::JoinRule,
    },
};
use uxide::prelude::*;

use crate::{
    action::run,
    ui::{Field, FieldKind, Form, MainButton, Note, size, space},
};

#[derive(Clone, Copy, PartialEq)]
enum Join {
    Invited,
    Ask,
    Anybody,
}

#[derive(Clone, Copy, PartialEq)]
enum Reads {
    SinceJoining,
    SinceInvited,
    Everything,
    World,
}

#[component]
pub fn Access(room: Room) -> impl IntoView {
    let join = signal(match room.join_rule() {
        Some(JoinRule::Public) => Join::Anybody,
        Some(JoinRule::Knock | JoinRule::KnockRestricted(_)) => Join::Ask,
        _ => Join::Invited,
    });
    let reads = signal(match room.history_visibility_or_default() {
        HistoryVisibility::Joined => Reads::SinceJoining,
        HistoryVisibility::Invited => Reads::SinceInvited,
        HistoryVisibility::WorldReadable => Reads::World,
        _ => Reads::Everything,
    });
    let listed = signal(false);
    let encrypted = signal(room.encryption_state().is_encrypted());
    let address = signal(
        room.canonical_alias()
            .map(|alias| alias.alias().to_owned())
            .unwrap_or_default(),
    );
    let busy = signal(false);
    // What the server has now: only changes are sent.
    let before = signal((join.get(), reads.get(), false, address.get()));
    let asked = room.clone();
    spawn(async move {
        if let Ok(Visibility::Public) = asked.privacy_settings().get_room_visibility().await {
            listed.set(true);
            before.update(|before| before.2 = true);
        }
    });
    let room = stored(room);
    let save = move || {
        run(busy, "Not everything was saved", async move {
            let room = room.get();
            let settings = room.privacy_settings();
            let (old_join, old_reads, old_listed, old_address) = before.get();
            if join.get() != old_join {
                let rule = match join.get() {
                    Join::Invited => JoinRule::Invite,
                    Join::Ask => JoinRule::Knock,
                    Join::Anybody => JoinRule::Public,
                };
                settings.update_join_rule(rule).await?;
            }
            if reads.get() != old_reads {
                let reads = match reads.get() {
                    Reads::SinceJoining => HistoryVisibility::Joined,
                    Reads::SinceInvited => HistoryVisibility::Invited,
                    Reads::Everything => HistoryVisibility::Shared,
                    Reads::World => HistoryVisibility::WorldReadable,
                };
                settings.update_room_history_visibility(reads).await?;
            }
            let wanted = address.get().trim().trim_start_matches('#').to_owned();
            if wanted != old_address {
                let alias = (!wanted.is_empty())
                    .then(|| full(&room, &wanted))
                    .transpose()?;
                if let Some(alias) = &alias {
                    settings.publish_room_alias_in_room_directory(alias).await?;
                }
                settings.update_canonical_alias(alias, Vec::new()).await?;
            }
            if listed.get() != old_listed {
                let listed = if listed.get() {
                    Visibility::Public
                } else {
                    Visibility::Private
                };
                settings.update_room_visibility(listed).await?;
            }
            pop();
            Ok(())
        });
    };
    let encrypt = move || {
        confirm(
            "Encrypt the messages?",
            "This cannot be taken back. Messages from before stay as they are.",
            move || {
                run(busy, "The room is not encrypted", async move {
                    room.get().enable_encryption().await?;
                    encrypted.set(true);
                    Ok(())
                });
            },
        );
    };
    ux! {
        Form {
            Title { text: "Who can join" }
            RadioGroup {
                value: join,
                label: "Who can join",
                options: [
                    (Join::Invited, "People who are invited"),
                    (Join::Ask, "Anybody can ask to join"),
                    (Join::Anybody, "Anybody"),
                ],
            }
            Title { text: "Who can read what was said before" }
            RadioGroup {
                value: reads,
                label: "Who can read what was said before",
                options: [
                    (Reads::SinceJoining, "Members, from when they joined"),
                    (Reads::SinceInvited, "Members, from when they were invited"),
                    (Reads::Everything, "Members, everything"),
                    (Reads::World, "Anybody, also without joining"),
                ],
            }
            Title { text: "Address" }
            Field { label: "Such as tea-club", value: address, kind: FieldKind::Name }
            Row {
                align: Align::Center,
                gap: space::M,
                Text { grow: 1, font_size: size::BODY, "Show it in the list of public rooms" }
                Switch { value: listed, label: "Show it in the list of public rooms" }
            }
            MainButton { text: "Save", busy: busy, on_click: save }
            if encrypted.get() {
                Note { text: "Messages in this room are encrypted." }
            } else {
                Button { on_click: encrypt, "Encrypt the messages from now on" }
            }
        }
    }
}

/// The whole address of a room on the server of the user.
fn full(room: &Room, name: &str) -> Result<OwnedRoomAliasId, crate::error::Error> {
    let name = name.split(':').next().unwrap_or(name);
    let server = room.own_user_id().server_name();
    Ok(RoomAliasId::parse(format!("#{name}:{server}"))?)
}

#[component]
fn Title(text: &'static str) -> impl IntoView {
    ux! { Text { font_size: size::BODY, weight: Weight::Semibold, "{text}" } }
}
