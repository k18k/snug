//! What can be done with a message.

use matrix_sdk::{
    Room,
    ruma::{
        OwnedEventId, OwnedMxcUri, OwnedRoomId,
        events::room::message::{MessageType, RoomMessageEventContent},
    },
};
use matrix_sdk_ui::timeline::{EventTimelineItem, TimelineEventItemId};
use uxide::prelude::*;

use crate::{
    action::run,
    composer::Draft,
    describe,
    error::Error,
    people::Line,
    room::{self, Chat, Focus},
    rooms,
    ui::{Field, FieldKind, Form, MainButton, Note, SearchField, size, space},
};

/// What the menu offers as a quick reaction.
const QUICK: [&str; 3] = ["👍", "❤️", "😂"];
const MORE: [&str; 30] = [
    "👎", "🎉", "😮", "😢", "😡", "🙏", "👏", "🔥", "💯", "✅", "❌", "👀", "🤔", "🙈", "😍", "😎",
    "😴", "🤝", "💪", "👋", "🚀", "☕", "🍵", "🍕", "🎂", "🌞", "🌈", "🐱", "🐶", "💕",
];

fn react(chat: &Chat, id: &TimelineEventItemId, key: &str) {
    let (chat, id, key) = (chat.clone(), id.clone(), key.to_owned());
    run(chat.busy, "The reaction was not sent", async move {
        chat.timeline.toggle_reaction(&id, &key).await?;
        Ok(())
    });
}

/// The entries for one message. They are made anew each time the menu opens.
pub fn actions(
    chat: &Chat,
    event: &EventTimelineItem,
    who: &str,
) -> impl Fn() -> Vec<MenuItem> + 'static {
    let (chat, event, who) = (chat.clone(), event.clone(), who.to_owned());
    move || {
        let content = event.content();
        if content.is_redacted() {
            return Vec::new();
        }
        let id = event.identifier();
        let mut items = Vec::new();
        if let Some(event_id) = event.event_id().filter(|_| event.can_be_replied_to()) {
            let reply = Draft::Reply {
                event_id: event_id.to_owned(),
                who: who.clone(),
                text: describe::content(&who, content),
            };
            let draft = chat.draft;
            items.push(MenuItem::new("Reply", move || draft.set(reply.clone())));
            if chat.focus == Focus::Live {
                let root = content
                    .as_msglike()
                    .and_then(|message| message.thread_root.clone());
                let root = root.unwrap_or_else(|| event_id.to_owned());
                let chat = chat.clone();
                items.push(MenuItem::new("Reply in a thread", move || {
                    room::show(
                        &chat.account,
                        chat.timeline.room(),
                        Focus::Thread(root.clone()),
                    );
                }));
            }
        }
        for key in QUICK {
            let (chat, id) = (chat.clone(), id.clone());
            items.push(MenuItem::new(key, move || react(&chat, &id, key)));
        }
        let (more, target) = (chat.clone(), id.clone());
        items.push(MenuItem::new("Another reaction", move || {
            let (chat, id) = (more.clone(), target.clone());
            sheet(move || {
                ux! {
                    Stack { title: "React", Reactions { chat: chat.clone(), id: id.clone() } }
                }
            });
        }));
        if let Some(message) = content.as_message() {
            let text = message.body().to_owned();
            if event.is_editable() {
                let edit = Draft::Edit {
                    id: id.clone(),
                    text: text.clone(),
                };
                let draft = chat.draft;
                items.push(MenuItem::new("Edit", move || draft.set(edit.clone())));
            }
            items.push(MenuItem::new("Copy", move || copy_to_clipboard(&text)));
            let (from, kind) = (chat.clone(), message.msgtype().clone());
            items.push(MenuItem::new("Forward", move || {
                let (chat, kind) = (from.clone(), kind.clone());
                push("Forward to", move || {
                    ux! {
                        Forward { chat: chat.clone(), message: Forwarded(kind.clone()) }
                    }
                });
            }));
            if let Some(event_id) = event.event_id().filter(|_| message.is_edited()) {
                let (chat, event_id) = (chat.clone(), event_id.to_owned());
                items.push(MenuItem::new("Earlier versions", move || {
                    let (chat, event_id) = (chat.clone(), event_id.clone());
                    push("Earlier versions", move || {
                        ux! {
                            Versions { chat: chat.clone(), id: event_id.clone() }
                        }
                    });
                }));
            }
        }
        if let Some(event_id) = event.event_id() {
            items.extend(for_the_room(&chat, event_id.to_owned(), event.is_own()));
        }
        let failed = event.send_state().is_some();
        if event.is_own() || chat.may_redact {
            let chat = chat.clone();
            let delete = move || {
                let (chat, id) = (chat.clone(), id.clone());
                confirm(
                    "Delete the message?",
                    if failed {
                        "It was not sent yet."
                    } else {
                        "It disappears for everybody in the room."
                    },
                    move || {
                        let (chat, id) = (chat.clone(), id.clone());
                        run(chat.busy, "The message is still there", async move {
                            Ok(chat.timeline.redact(&id, None).await?)
                        });
                    },
                );
            };
            items.push(MenuItem::new("Delete", delete).destructive());
        }
        items
    }
}

/// Entries for a message that the server has.
fn for_the_room(chat: &Chat, id: OwnedEventId, own: bool) -> Vec<MenuItem> {
    let mut items = Vec::new();
    let busy = chat.busy;
    let room = chat.timeline.room().clone();
    if chat.may_pin {
        let pinned = room
            .pinned_event_ids()
            .is_some_and(|pinned| pinned.contains(&id));
        let (room, id) = (room.clone(), id.clone());
        items.push(MenuItem::new(
            if pinned { "Unpin" } else { "Pin" },
            move || {
                let (room, id) = (room.clone(), id.clone());
                run(busy, "That did not work", async move {
                    if pinned {
                        room.unpin_event(&id).await?;
                    } else {
                        room.pin_event(&id).await?;
                    }
                    Ok(())
                });
            },
        ));
    }
    let (linked, target) = (room.clone(), id.clone());
    items.push(MenuItem::new("Copy a link", move || {
        let (room, id) = (linked.clone(), target.clone());
        run(busy, "There is no link", async move {
            copy_to_clipboard(&room.matrix_to_event_permalink(id).await?.to_string());
            Ok(())
        });
    }));
    if !own {
        items.push(MenuItem::new("Report", move || {
            let (room, id) = (room.clone(), id.clone());
            push(
                "Report",
                move || ux! { Report { room: room.clone(), id: id.clone() } },
            );
        }));
    }
    items
}

#[component]
fn Reactions(chat: Chat, id: TimelineEventItemId) -> impl IntoView {
    let typed = signal(String::new());
    let busy = signal(false);
    let here = stored((chat, id));
    let send = move |key: String| {
        let (chat, id) = here.get();
        run(busy, "The reaction was not sent", async move {
            chat.timeline.toggle_reaction(&id, &key).await?;
            dismiss();
            Ok(())
        });
    };
    ux! {
        Form {
            Row {
                wrap: true,
                gap: space::M,
                justify: Justify::Center,
                for key in QUICK.into_iter().chain(MORE) {
                    View {
                        label: key,
                        on_click: move || send(key.to_owned()),
                        Text { font_size: size::TITLE, "{key}" }
                    }
                }
            }
            Field { label: "Any other emoji or word", value: typed, kind: FieldKind::Text }
            MainButton {
                text: "React",
                busy: busy,
                on_click: move || {
                    let key = typed.get().trim().to_owned();
                    if !key.is_empty() {
                        send(key);
                    }
                },
            }
        }
    }
}

#[component]
fn Report(room: Room, id: OwnedEventId) -> impl IntoView {
    let reason = signal(String::new());
    let busy = signal(false);
    let here = stored((room, id));
    let send = move || {
        let (room, id) = here.get();
        let reason = Some(reason.get()).filter(|reason| !reason.trim().is_empty());
        run(busy, "The report was not sent", async move {
            room.report_content(id, reason).await?;
            pop();
            Ok(())
        });
    };
    ux! {
        Form {
            Note {
                text: "The people who run your server will see this message and what you write.",
            }
            Field { label: "What is wrong with it?", value: reason, kind: FieldKind::Text }
            MainButton { text: "Report", busy: busy, on_click: send }
        }
    }
}

/// What the message said before it was changed, the newest first.
#[component]
fn Versions(chat: Chat, id: OwnedEventId) -> impl IntoView {
    let versions = signal(Load::<Vec<(String, String)>>::Loading);
    spawn(async move {
        versions.set(match chat.timeline.edit_revisions(&id).await {
            Ok(all) => Load::Ready(
                all.iter()
                    .rev()
                    .map(|version| {
                        let when = version.timestamp.map(describe::time).unwrap_or_default();
                        (describe::content("", &version.content), when)
                    })
                    .collect(),
            ),
            Err(error) => Load::Failed(error.to_string()),
        });
    });
    ux! {
        Form {
            match versions.get() {
                Load::Loading => { Spinner { label: "Loading" } }
                Load::Failed(error) => { Note { text: error } }
                Load::Ready(versions) => {
                    for (text, when) in versions.clone() {
                        View {
                            gap: space::XS,
                            Text { font_size: size::BODY, "{text}" }
                            Text { font_size: size::SMALL, color: Color::SecondaryText, "{when}" }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
struct Forwarded(MessageType);

/// A room that a message can go to.
#[derive(Clone, PartialEq)]
struct Goal {
    id: OwnedRoomId,
    name: String,
    topic: String,
    picture: Option<OwnedMxcUri>,
}

impl Goal {
    fn of(room: &Room) -> Self {
        Self {
            id: room.room_id().to_owned(),
            name: rooms::name(room),
            topic: room.topic().unwrap_or_default(),
            picture: room.avatar_url(),
        }
    }
}

/// Chooses the room that a message goes to.
#[component]
fn Forward(chat: Chat, message: Forwarded) -> impl IntoView {
    let words = signal(String::new());
    let busy = signal(false);
    let client = chat.account.client.clone();
    let mut all = client.joined_rooms();
    all.retain(|room| !room.is_space());
    all.sort_by_key(|room| rooms::name(room).to_lowercase());
    let here = stored((client, all, chat.account, message));
    let found = memo(move || {
        let words = words.get().to_lowercase();
        here.with(|(_, all, ..)| {
            let hits = all
                .iter()
                .filter(|room| rooms::name(room).to_lowercase().contains(&words));
            hits.take(50).map(Goal::of).collect::<Vec<_>>()
        })
    });
    let send = move |id: OwnedRoomId| {
        let (client, _, account, message) = here.get();
        run(busy, "The message was not sent", async move {
            let room = client
                .get_room(&id)
                .ok_or_else(|| Error::from("This room is gone."))?;
            room.send(RoomMessageEventContent::new(message.0)).await?;
            pop_to_root();
            room::open(&account, &room);
            Ok(())
        });
    };
    ux! {
        Form {
            SearchField { label: "Search rooms", value: words }
            for room in found.get() {
                View {
                    on_click: {
                        let id = room.id.clone();
                        move || send(id.clone())
                    },
                    Line {
                        client: here.get().0,
                        name: room.name.clone(),
                        detail: room.topic.clone(),
                        picture: room.picture.clone(),
                    }
                }
            }
        }
    }
}
