//! One message with everything on it, or one line for anything else that happened.

use matrix_sdk::ruma::events::room::message::MessageType;
use matrix_sdk_ui::timeline::{
    EventSendState, EventTimelineItem, InReplyToDetails, MsgLikeContent, MsgLikeKind, Profile,
    SendTarget, TimelineDetails, TimelineItemContent,
};
use uxide::prelude::*;

use crate::{
    composer::Draft,
    describe,
    error::explain,
    media::{Avatar, Picture, share_media},
    room::Chat,
    ui::{Fixed, INK, LIME, OWN, RADIUS, SOFT, size, space},
};

const PICTURE: f64 = 32.0;
/// What the menu of a message offers as a quick reaction.
const REACTIONS: [&str; 4] = ["👍", "❤️", "😂", "🎉"];

/// A line in the middle that nobody has written.
#[component]
pub fn Aside(text: String) -> impl IntoView {
    ux! {
        View {
            padding_x: space::XL,
            padding_y: space::S,
            Text {
                font_size: size::SMALL,
                color: Color::SecondaryText,
                align: Align::Center,
                "{text}"
            }
        }
    }
}

#[component]
pub fn Message(chat: Chat, event: EventTimelineItem, begins_group: bool) -> impl IntoView {
    let own = event.is_own();
    let who = describe::sender(event.sender(), event.sender_profile());
    let picture = signal(match event.sender_profile() {
        TimelineDetails::Ready(Profile { avatar_url, .. }) => avatar_url.clone(),
        _ => None,
    });
    let client = stored(chat.timeline.room().client());
    let failed = matches!(
        event.send_state(),
        Some(EventSendState::SendingFailed { .. })
    );
    let content = event.content().as_msglike().cloned();
    let name = signal(who.clone());
    let menu = actions(&chat, &event, &who);
    let widest = window_size().width * 0.78;
    let reactions = stored(
        event
            .reactions()
            .iter()
            .map(|(key, senders)| Reaction {
                key: key.clone(),
                count: senders.len(),
                own: senders.contains_key(chat.timeline.room().own_user_id()),
            })
            .collect::<Vec<_>>(),
    );
    let id = stored((chat, event.identifier()));

    ux! {
        View {
            padding_x: space::M,
            padding_top: if begins_group { space::S } else { 2.0 },
            align: if own { Align::End } else { Align::Start },
            Row {
                gap: space::S,
                align: Align::Start,
                if !own {
                    View {
                        width: PICTURE,
                        if begins_group {
                            Avatar {
                                client: client.get(),
                                name: name,
                                picture: picture,
                                size: PICTURE,
                            }
                        }
                    }
                }
                View {
                    gap: space::XS,
                    align: if own { Align::End } else { Align::Start },
                    max_width: widest,
                    if begins_group && !own {
                        Text {
                            font_size: size::SMALL,
                            weight: Weight::Semibold,
                            color: Color::SecondaryText,
                            max_lines: 1,
                            "{who}"
                        }
                    }
                    View {
                        context_menu: menu,
                        padding: space::S + 2.0,
                        gap: space::XS,
                        corner_radius: RADIUS,
                        background: if own { OWN } else { SOFT },
                        if let Some(content) = content.clone().map(Fixed) {
                            if let Some(reply) = content.0.in_reply_to.clone().map(Fixed) {
                                Quote { chat: id.get().0, reply: reply.0 }
                            }
                            Content { client: client.get(), kind: content.0.kind.clone() }
                        }
                        Text {
                            font_size: size::SMALL,
                            max_scale: 1.3,
                            color: Color::SecondaryText,
                            align: Align::End,
                            text: footer(&event),
                        }
                    }
                    if !reactions.with(Vec::is_empty) {
                        Row {
                            wrap: true,
                            gap: space::XS,
                            for reaction in reactions.get() {
                                Chip {
                                    reaction: reaction.clone(),
                                    on_click: move || {
                                        let ((chat, id), key) = (id.get(), reaction.key.clone());
                                        act(async move {
                                            chat.timeline.toggle_reaction(&id, &key).await.map(drop)
                                        });
                                    },
                                }
                            }
                        }
                    }
                    if failed {
                        Button {
                            on_click: move || {
                                let (chat, id) = id.get();
                                act(async move {
                                    chat.timeline
                                        .retry_send(&id, SendTarget::Event)
                                        .await
                                        .map(drop)
                                });
                            },
                            "Not sent. Try again"
                        }
                    }
                }
            }
        }
    }
}

/// Does something with a message, and says so if it did not work.
fn act(work: impl Future<Output = Result<(), matrix_sdk_ui::timeline::Error>> + 'static) {
    spawn(async move {
        if let Err(error) = work.await {
            alert("That did not work", &explain(&error.into()));
        }
    });
}

/// The time, and whether others have it.
fn footer(event: &EventTimelineItem) -> String {
    let mut parts = Vec::new();
    if event
        .content()
        .as_message()
        .is_some_and(|message| message.is_edited())
    {
        parts.push("edited".to_owned());
    }
    parts.push(match event.send_state() {
        Some(EventSendState::NotSentYet {
            progress: Some(progress),
        }) if progress.progress.total > 0 => {
            format!(
                "{} %",
                progress.progress.current * 100 / progress.progress.total
            )
        }
        Some(EventSendState::NotSentYet { .. }) => "sending".into(),
        Some(EventSendState::SendingFailed { .. }) => "not sent".into(),
        Some(EventSendState::Sent { .. }) | None => describe::time(event.timestamp()),
    });
    let readers = event
        .read_receipts()
        .keys()
        .filter(|user| *user != event.sender())
        .count();
    if event.is_own() && readers > 0 {
        parts.push("read".into());
    }
    parts.join(" · ")
}

fn actions(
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
        for key in REACTIONS {
            let (chat, id) = (chat.clone(), id.clone());
            items.push(MenuItem::new(key, move || {
                let (chat, id) = (chat.clone(), id.clone());
                act(async move { chat.timeline.toggle_reaction(&id, key).await.map(drop) });
            }));
        }
        if let Some(event_id) = event.event_id().filter(|_| event.can_be_replied_to()) {
            let reply = Draft::Reply {
                event_id: event_id.to_owned(),
                who: who.clone(),
                text: describe::content(&who, content),
            };
            let draft = chat.draft;
            items.push(MenuItem::new("Reply", move || draft.set(reply.clone())));
        }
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
        }
        if event.is_own() {
            let (chat, id) = (chat.clone(), id.clone());
            let delete = move || {
                let (chat, id) = (chat.clone(), id.clone());
                confirm(
                    "Delete the message?",
                    "It disappears for everybody in the room.",
                    move || {
                        let (chat, id) = (chat.clone(), id.clone());
                        act(async move { chat.timeline.redact(&id, None).await });
                    },
                );
            };
            items.push(MenuItem::new("Delete", delete).destructive());
        }
        items
    }
}

/// The message that this one answers.
#[component]
fn Quote(chat: Chat, reply: InReplyToDetails) -> impl IntoView {
    let (who, text) = match &reply.event {
        TimelineDetails::Ready(event) => {
            let who = describe::sender(&event.sender, &event.sender_profile);
            let text = describe::content(&who, &event.content);
            (who, text)
        }
        TimelineDetails::Unavailable => {
            spawn(async move {
                // The timeline shows the result in the next version of this message.
                let _ = chat.timeline.fetch_details_for_event(&reply.event_id).await;
            });
            ("Reply".into(), "Loading".into())
        }
        TimelineDetails::Pending => ("Reply".into(), "Loading".into()),
        TimelineDetails::Error(_) => ("Reply".into(), "The message cannot be shown".into()),
    };
    ux! {
        View {
            border_start: 3,
            border_color: Color::SecondaryText,
            padding_start: space::S,
            Text { font_size: size::SMALL, weight: Weight::Semibold, max_lines: 1, "{who}" }
            Text { font_size: size::SMALL, color: Color::SecondaryText, max_lines: 2, "{text}" }
        }
    }
}

#[component]
fn Content(client: matrix_sdk::Client, kind: MsgLikeKind) -> impl IntoView {
    let text = describe::content(
        "",
        &TimelineItemContent::MsgLike(MsgLikeContent::redacted().with_kind(kind.clone())),
    );
    let message = if let MsgLikeKind::Message(message) = &kind {
        Some(message.msgtype().clone())
    } else {
        None
    };
    ux! {
        match Fixed(message.clone()) {
            Fixed(Some(MessageType::Image(image))) => {
                Picture {
                    client: client.clone(),
                    source: image.source.clone(),
                    name: image.filename().to_owned(),
                    info: image.info.clone(),
                }
                if let Some(caption) = image.caption().map(str::to_owned) {
                    Text { font_size: size::BODY, "{caption}" }
                }
            }
            Fixed(Some(MessageType::File(file))) => {
                Row {
                    gap: space::S,
                    align: Align::Center,
                    on_click: {
                        let (client, file) = (client.clone(), file.clone());
                        move || {
                            let (client, file) = (client.clone(), file.clone());
                            spawn(async move {
                                let mime =
                                    file.info.as_ref().and_then(|info| info.mimetype.clone());
                                let mime =
                                    mime.unwrap_or_else(|| "application/octet-stream".into());
                                share_media(&client, file.source.clone(), file.filename(), &mime)
                                    .await;
                            })
                        }
                    },
                    Icon { path: icons::FILE }
                    Text { font_size: size::BODY, weight: Weight::Medium, max_lines: 2, "{text}" }
                }
            }
            Fixed(Some(_)) => { Text { font_size: size::BODY, selectable: false, "{text}" } }
            Fixed(None) => { Text { font_size: size::BODY, color: Color::SecondaryText, "{text}" } }
        }
    }
}

#[derive(Clone, PartialEq)]
struct Reaction {
    key: String,
    count: usize,
    own: bool,
}

#[component]
fn Chip(reaction: Reaction, on_click: Handler) -> impl IntoView {
    const HEIGHT: f64 = 28.0;
    let Reaction { key, count, own } = reaction;
    ux! {
        View {
            height: HEIGHT,
            corner_radius: HEIGHT / 2.0,
            padding_x: space::S,
            justify: Justify::Center,
            background: if own { LIME } else { SOFT },
            selected: own,
            on_click: move || on_click.run(),
            Text {
                font_size: size::SMALL,
                max_scale: 1,
                color: if own { INK } else { Color::Text },
                "{key} {count}"
            }
        }
    }
}
