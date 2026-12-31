//! One message with everything on it, or one line for anything else that happened.

use matrix_sdk::ruma::{
    OwnedEventId,
    events::room::{
        MediaSource,
        message::{
            FormattedBody, ImageMessageEventContent, MessageFormat, MessageType,
            TextMessageEventContent,
        },
    },
};
use matrix_sdk_ui::timeline::{
    EventSendState, EventTimelineItem, InReplyToDetails, MsgLikeContent, MsgLikeKind, Profile,
    SendTarget, TimelineDetails, TimelineItemContent,
};
use uxide::prelude::*;

use crate::{
    action::run,
    describe,
    media::{Avatar, Picture, share_media},
    menu::actions,
    poll::Poll,
    preview::Preview,
    rich::{self, RichText},
    room::{self, Chat, Focus},
    sound::{Film, PLAY, Sound},
    ui::{Fixed, INK, LIME, OWN, RADIUS, SOFT, size, space},
};

const PICTURE: f64 = 32.0;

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
    let busy = chat.busy;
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
    let thread = content.as_ref().and_then(|content| {
        let replies = content.thread_summary.as_ref()?.num_replies;
        let root = event.event_id()?.to_owned();
        (chat.focus == Focus::Live && replies > 0).then_some((root, replies))
    });
    let place = (event.event_id().map(ToOwned::to_owned), own, who.clone());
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
                            Content {
                                chat: id.get().0,
                                kind: Fixed(content.0.kind.clone()),
                                place: place.clone(),
                            }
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
                                        run(busy, "That did not work", async move {
                                            chat.timeline.toggle_reaction(&id, &key).await?;
                                            Ok(())
                                        });
                                    },
                                }
                            }
                        }
                    }
                    if let Some((root, replies)) = thread.clone() {
                        Button {
                            on_click: move || {
                                let (chat, _) = id.get();
                                let room = chat.timeline.room();
                                room::show(&chat.account, room, Focus::Thread(root.clone()));
                            },
                            text: match replies {
                                1 => "1 reply in the thread".to_owned(),
                                _ => format!("{replies} replies in the thread"),
                            },
                        }
                    }
                    if failed {
                        Button {
                            on_click: move || {
                                let (chat, id) = id.get();
                                run(busy, "Not sent", async move {
                                    chat.timeline.retry_send(&id, SendTarget::Event).await?;
                                    Ok(())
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
fn Content(
    chat: Chat,
    kind: Fixed<MsgLikeKind>,
    place: (Option<OwnedEventId>, bool, String),
) -> impl IntoView {
    let (id, own, who) = place;
    let kind = kind.0;
    let text = describe::content(
        &who,
        &TimelineItemContent::MsgLike(MsgLikeContent::redacted().with_kind(kind.clone())),
    );
    let client = chat.account.client.clone();
    ux! {
        match Fixed(kind.clone()) {
            Fixed(MsgLikeKind::Message(message)) => {
                Said {
                    chat: chat.clone(),
                    message: Fixed(message.msgtype().clone()),
                    text: text.clone(),
                }
            }
            Fixed(MsgLikeKind::Poll(state)) => {
                Poll { chat: chat.clone(), state: Fixed(state), id: id.clone(), own: own }
            }
            Fixed(MsgLikeKind::Sticker(sticker)) => {
                Picture {
                    client: client.clone(),
                    source: MediaSource::from(sticker.content().source.clone()),
                    name: text.clone(),
                    info: Some(Box::new(sticker.content().info.clone())),
                }
            }
            Fixed(_) => { Text { font_size: size::BODY, color: Color::SecondaryText, "{text}" } }
        }
    }
}

/// What somebody has written or attached.
#[component]
fn Said(chat: Chat, message: Fixed<MessageType>, text: String) -> impl IntoView {
    let client = chat.account.client.clone();
    let mime = |mime: Option<String>, other: &str| mime.unwrap_or_else(|| other.to_owned());
    ux! {
        match Fixed(message.0.clone()) {
            Fixed(MessageType::Text(said)) => {
                Words { chat: chat.clone(), said: said }
            }
            Fixed(MessageType::Notice(said)) => {
                RichText {
                    chat: chat.clone(),
                    body: said.body.clone(),
                    html: html(&said.formatted),
                }
            }
            Fixed(MessageType::Image(image)) => { Photo { chat: chat.clone(), image: image } }
            Fixed(MessageType::Audio(audio)) => {
                Sound {
                    client: client.clone(),
                    source: audio.source.clone(),
                    mime: mime(
                        audio.info.as_ref().and_then(|info| info.mimetype.clone()),
                        "audio/mp4",
                    ),
                    name: if audio.voice.is_some() {
                        "Voice message".to_owned()
                    } else {
                        audio.filename().to_owned()
                    },
                }
            }
            Fixed(MessageType::Video(video)) => {
                Row {
                    gap: space::S,
                    align: Align::Center,
                    on_click: {
                        let (client, source) = (client.clone(), video.source.clone());
                        let mime = mime(
                            video.info.as_ref().and_then(|info| info.mimetype.clone()),
                            "video/mp4",
                        );
                        move || {
                            let (client, source, mime) =
                                (client.clone(), source.clone(), mime.clone());
                            push("Video", move || ux! {
                                Film {
                                    client: client.clone(),
                                    source: source.clone(),
                                    mime: mime.clone(),
                                }
                            });
                        }
                    },
                    Icon { path: PLAY }
                    Text {
                        font_size: size::BODY,
                        weight: Weight::Medium,
                        max_lines: 2,
                        text: video.filename().to_owned(),
                    }
                }
            }
            Fixed(MessageType::Location(place)) => {
                Row {
                    gap: space::S,
                    align: Align::Center,
                    on_click: {
                        let place = place.geo_uri.clone();
                        move || open_map(&place)
                    },
                    Icon { path: PLACE }
                    Text {
                        font_size: size::BODY,
                        weight: Weight::Medium,
                        "Show the place on a map"
                    }
                }
            }
            Fixed(MessageType::File(file)) => {
                Row {
                    gap: space::S,
                    align: Align::Center,
                    on_click: {
                        let (client, file) = (client.clone(), file.clone());
                        move || {
                            let (client, file) = (client.clone(), file.clone());
                            spawn(async move {
                                let info = file.info.as_ref();
                                let mime = info.and_then(|info| info.mimetype.clone());
                                let mime =
                                    mime.unwrap_or_else(|| "application/octet-stream".into());
                                share_media(&client, file.source.clone(), file.filename(), &mime)
                                    .await;
                            });
                        }
                    },
                    Icon { path: icons::FILE }
                    Text { font_size: size::BODY, weight: Weight::Medium, max_lines: 2, "{text}" }
                }
            }
            Fixed(_) => { Text { font_size: size::BODY, "{text}" } }
        }
    }
}

#[component]
fn Words(chat: Chat, said: TextMessageEventContent) -> impl IntoView {
    let link = page(&chat, &said);
    let client = chat.account.client.clone();
    ux! {
        RichText { chat: chat, body: said.body.clone(), html: html(&said.formatted) }
        if let Some(link) = link.clone() {
            Preview { client: client.clone(), link: link }
        }
    }
}

#[component]
fn Photo(chat: Chat, image: ImageMessageEventContent) -> impl IntoView {
    let caption = image.caption().map(|caption| {
        let html = image
            .formatted_caption()
            .map(|caption| caption.body.clone());
        (caption.to_owned(), html)
    });
    let shown = stored(chat.clone());
    ux! {
        Picture {
            client: chat.account.client.clone(),
            source: image.source.clone(),
            name: image.filename().to_owned(),
            info: image.info.clone(),
        }
        if let Some((body, html)) = caption.clone() {
            RichText { chat: shown.get(), body: body, html: html }
        }
    }
}

const PLACE: &str =
    "M12 21s7-6 7-12a7 7 0 0 0-14 0c0 6 7 12 7 12Z M12 11.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5Z";

/// The page to say more about. In an encrypted room the server must not hear of it.
fn page(chat: &Chat, said: &TextMessageEventContent) -> Option<String> {
    let room = chat.timeline.room();
    if !room.encryption_state().is_unknown() && !room.encryption_state().is_encrypted() {
        rich::first_page(&said.body, html(&said.formatted).as_deref())
    } else {
        None
    }
}

fn html(formatted: &Option<FormattedBody>) -> Option<String> {
    let formatted = formatted.as_ref()?;
    (formatted.format == MessageFormat::Html).then(|| formatted.body.clone())
}

/// Opens a `geo:` address in the browser, which every phone has.
fn open_map(place: &str) {
    let place = place.trim_start_matches("geo:");
    let mut parts = place.split([',', ';', '?']);
    if let (Some(latitude), Some(longitude)) = (parts.next(), parts.next()) {
        open_url(&format!(
            "https://www.openstreetmap.org/?mlat={latitude}&mlon={longitude}#map=16/{latitude}/{longitude}"
        ));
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
