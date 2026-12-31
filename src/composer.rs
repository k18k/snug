//! Where messages are written.

use std::{path::PathBuf, time::Duration};

use matrix_sdk::{
    RoomMemberships,
    attachment::{AttachmentInfo, BaseAudioInfo, BaseFileInfo, BaseImageInfo, BaseVideoInfo},
    reqwest::Url,
    room::edit::EditedContent,
    ruma::{
        OwnedEventId, OwnedUserId, UInt,
        events::room::message::{RoomMessageEventContent, TextMessageEventContent},
    },
};
use matrix_sdk_ui::timeline::{AttachmentConfig, TimelineEventItemId};
use uxide::{
    location::{Accuracy, Location},
    prelude::*,
};

use crate::{
    error::{Error, explain},
    poll::NewPoll,
    rich,
    room::Chat,
    sound::{MICROPHONE, Recorder},
    ui::{INK, LIME, SOFT, size, space},
};

/// The height of the buttons, and of the field with one line.
const HEIGHT: f64 = 40.0;
const SEND: &str = "M12 19V5 M6 11l6-6 6 6";

/// What the next message is.
#[derive(Clone, Default, PartialEq)]
pub enum Draft {
    #[default]
    New,
    Reply {
        event_id: OwnedEventId,
        who: String,
        text: String,
    },
    Edit {
        id: TimelineEventItemId,
        text: String,
    },
}

#[component]
pub fn Composer(chat: Chat) -> impl IntoView {
    let text = signal(String::new());
    let field = focus_handle();
    // The people that were chosen from the suggestions.
    let named = signal(Vec::<(String, OwnedUserId)>::new());
    let records = signal(false);
    let draft = chat.draft;
    let chat = stored(chat);

    effect(move || match draft.get() {
        Draft::New => {}
        Draft::Reply { .. } => field.take(),
        Draft::Edit { text: old, .. } => {
            text.set(old);
            field.take();
        }
    });
    let writes = memo(move || !text.with(String::is_empty));
    effect(move || {
        let writes = writes.get();
        spawn(async move {
            // Nobody misses it when it does not arrive.
            let _ = chat.get().timeline.room().typing_notice(writes).await;
        });
    });

    let send = move || {
        let message = text.get().trim().to_owned();
        if message.is_empty() {
            return;
        }
        let kind = draft.get();
        let content = rich::compose(&message, &named.get());
        batch(|| {
            named.set(Vec::new());
            text.set(String::new());
            draft.set(Draft::New);
        });
        spawn(async move {
            let timeline = chat.get().timeline;
            let sent = match kind {
                Draft::New => timeline
                    .send(RoomMessageEventContent::from(content).into())
                    .await
                    .map(drop),
                Draft::Reply { event_id, .. } => {
                    timeline.send_reply(content, event_id).await.map(drop)
                }
                Draft::Edit { id, .. } => {
                    timeline
                        .edit(&id, EditedContent::RoomMessage(content))
                        .await
                }
            };
            if let Err(error) = sent {
                text.set(message);
                alert("Not sent", &explain(&error.into()));
            }
        });
    };
    // What is written, and the message that is answered, go along.
    let attach = move |file: PickedFile| {
        let kind = draft.get();
        let (words, answers) = match &kind {
            Draft::Edit { .. } => (String::new(), None),
            Draft::New => (text.get(), None),
            Draft::Reply { event_id, .. } => (text.get(), Some(event_id.clone())),
        };
        if !matches!(kind, Draft::Edit { .. }) {
            batch(|| {
                text.set(String::new());
                draft.set(Draft::New);
            });
        }
        spawn(async move {
            if let Err(error) = send_file(&chat.get(), file, &words, answers).await {
                if text.with(String::is_empty) {
                    text.set(words);
                }
                alert("The file was not sent", &explain(&error));
            }
        });
    };

    let recorded = move |recording: Option<(PickedFile, u32)>| {
        records.set(false);
        let Some((file, seconds)) = recording else {
            return;
        };
        spawn(async move {
            let info = AttachmentInfo::Voice(BaseAudioInfo {
                duration: Some(Duration::from_secs(seconds.into())),
                size: UInt::try_from(file.size).ok(),
                // Others draw it; an even line stands for "not measured".
                waveform: Some(vec![0.5; 30]),
            });
            if let Err(error) = send_as(&chat.get(), file, info, "", None).await {
                alert("The recording was not sent", &explain(&error));
            }
        });
    };

    ux! {
        View {
            padding_x: space::M,
            padding_y: space::S,
            gap: space::S,
            background: Color::Background,
            match draft.get() {
                Draft::New => {}
                Draft::Reply { who, text, .. } => {
                    Banner {
                        title: format!("Reply to {who}"),
                        text: text,
                        on_close: move || draft.set(Draft::New),
                    }
                }
                Draft::Edit { text: old, .. } => {
                    Banner {
                        title: "Edit the message",
                        text: old,
                        on_close: move || {
                            draft.set(Draft::New);
                            text.set(String::new());
                        },
                    }
                }
            }
            Suggestions { chat: chat.get(), text: text, named: named }
            if records.get() {
                Recorder { on_done: recorded }
            }
            Row {
                gap: space::S,
                align: Align::End,
                View {
                    width: HEIGHT,
                    height: HEIGHT,
                    corner_radius: HEIGHT / 2.0,
                    background: SOFT,
                    align: Align::Center,
                    justify: Justify::Center,
                    label: "Attach",
                    menu: move || {
                        [
                            MenuItem::new("Photo", move || pick_photo(attach)),
                            MenuItem::new("Camera", move || take_photo(attach)),
                            MenuItem::new("File", move || pick_file(attach)),
                            MenuItem::new("Poll", move || push("New poll", move || ux! {
                                NewPoll { chat: chat.get() }
                            })),
                            MenuItem::new("Where I am", move || send_place(chat.get())),
                        ]
                    },
                    Icon { path: icons::PLUS, size: 20 }
                }
                View {
                    grow: 1,
                    min_width: 0,
                    corner_radius: HEIGHT / 2.0,
                    background: SOFT,
                    padding_x: space::M,
                    padding_y: 9,
                    TextInput {
                        value: text,
                        placeholder: "Message",
                        label: "Message",
                        multiline: true,
                        bare: true,
                        max_lines: 6,
                        font_size: size::BODY,
                        focus: field,
                    }
                }
                if writes.get() {
                    View {
                        width: HEIGHT,
                        height: HEIGHT,
                        corner_radius: HEIGHT / 2.0,
                        background: LIME,
                        align: Align::Center,
                        justify: Justify::Center,
                        label: "Send",
                        on_click: send,
                        Icon { path: SEND, size: 20, color: INK }
                    }
                } else if !records.get() {
                    View {
                        width: HEIGHT,
                        height: HEIGHT,
                        corner_radius: HEIGHT / 2.0,
                        background: SOFT,
                        align: Align::Center,
                        justify: Justify::Center,
                        label: "Record a voice message",
                        on_click: move || records.set(true),
                        Icon { path: MICROPHONE, size: 20 }
                    }
                }
            }
        }
    }
}

/// What the message will belong to, over the field.
#[component]
fn Banner(title: String, text: String, on_close: Handler) -> impl IntoView {
    ux! {
        Row {
            gap: space::S,
            align: Align::Center,
            View {
                grow: 1,
                border_start: 3,
                border_color: Color::SecondaryText,
                padding_start: space::S,
                Text { font_size: size::SMALL, weight: Weight::Semibold, max_lines: 1, "{title}" }
                Text { font_size: size::SMALL, color: Color::SecondaryText, max_lines: 1, "{text}" }
            }
            IconButton {
                icon: icons::CLOSE,
                label: "Cancel",
                size: 20,
                on_click: move || on_close.run(),
            }
        }
    }
}

/// Hands a file to the timeline, which encrypts and uploads it and shows how far it is.
async fn send_file(
    chat: &Chat,
    file: PickedFile,
    words: &str,
    answers: Option<OwnedEventId>,
) -> Result<(), Error> {
    let size = UInt::try_from(file.size).ok();
    let info = match imagesize::size(path(&file)?) {
        Ok(picture) => AttachmentInfo::Image(BaseImageInfo {
            width: UInt::try_from(picture.width).ok(),
            height: UInt::try_from(picture.height).ok(),
            size,
            ..Default::default()
        }),
        Err(_) if file.mime.starts_with("video/") => AttachmentInfo::Video(BaseVideoInfo {
            size,
            ..Default::default()
        }),
        Err(_) if file.mime.starts_with("audio/") => AttachmentInfo::Audio(BaseAudioInfo {
            size,
            ..Default::default()
        }),
        Err(_) => AttachmentInfo::File(BaseFileInfo { size }),
    };
    send_as(chat, file, info, words, answers).await
}

async fn send_as(
    chat: &Chat,
    file: PickedFile,
    info: AttachmentInfo,
    words: &str,
    answers: Option<OwnedEventId>,
) -> Result<(), Error> {
    let words = words.trim();
    let config = AttachmentConfig {
        info: Some(info),
        caption: (!words.is_empty()).then(|| TextMessageEventContent::markdown(words)),
        in_reply_to: answers,
        ..Default::default()
    };
    let sending = chat
        .timeline
        .send_attachment(path(&file)?, file.mime.parse()?, config);
    Ok(sending.await?)
}

/// Where a file that the user has picked is on this phone.
pub fn path(file: &PickedFile) -> Result<PathBuf, Error> {
    Ok(Url::parse(&file.url)?
        .to_file_path()
        .map_err(|()| "This file is not on the phone.")?)
}

/// Sends where the user is now, once.
fn send_place(chat: Chat) {
    confirm(
        "Send where you are?",
        "Everybody in the room sees this place. It does not follow you.",
        move || {
            let chat = chat.clone();
            spawn(async move {
                let sent = async {
                    let here = Location::current(Accuracy::Exact).await?;
                    let place = format!("geo:{},{}", here.latitude, here.longitude);
                    let text = format!("I am here: {place}");
                    chat.timeline
                        .send_location(text, place, None, None, None, None)
                        .await?;
                    Ok::<(), Error>(())
                };
                if let Err(error) = sent.await {
                    alert("The place was not sent", &explain(&error));
                }
            });
        },
    );
}

/// The people of the room whose name begins like the word with an @ that is being typed.
#[component]
fn Suggestions(
    chat: Chat,
    text: Signal<String>,
    named: Signal<Vec<(String, OwnedUserId)>>,
) -> impl IntoView {
    const MOST: usize = 4;
    let people = signal(Vec::<(String, OwnedUserId)>::new());
    let room = stored(chat.timeline.room().clone());
    // What stands behind the last @, if a word begins there.
    let typed = memo(move || {
        text.with(|text| {
            let (before, word) = text.rsplit_once('@')?;
            let begins = before.is_empty() || before.ends_with(char::is_whitespace);
            (begins && !word.contains(char::is_whitespace)).then(|| word.to_lowercase())
        })
    });
    effect(move || {
        let Some(wanted) = typed.get() else {
            return people.set(Vec::new());
        };
        spawn(async move {
            let members = room.get().members_no_sync(RoomMemberships::JOIN).await;
            let found = members.unwrap_or_default().into_iter().filter(|member| {
                !member.is_account_user()
                    && (member.name().to_lowercase().starts_with(&wanted)
                        || member.user_id().localpart().starts_with(&wanted))
            });
            // They come late: the message may be sent by now.
            if typed.get_untracked() != Some(wanted.clone()) {
                return;
            }
            let found = found.take(MOST);
            people.set(
                found
                    .map(|member| (member.name().to_owned(), member.user_id().to_owned()))
                    .collect(),
            );
        });
    });
    let choose = move |(name, user): (String, OwnedUserId)| {
        text.update(|text| {
            if let Some(at) = text.rfind('@') {
                text.truncate(at);
            }
            text.push_str(&format!("@{name} "));
        });
        named.update(|named| named.push((name, user)));
    };
    ux! {
        for person in people.get() {
            View {
                padding_y: space::XS,
                label: format!("Mention {}", person.0),
                on_click: {
                    let person = person.clone();
                    move || choose(person.clone())
                },
                Text {
                    font_size: size::BODY,
                    weight: Weight::Medium,
                    max_lines: 1,
                    text: person.0.clone(),
                }
                Text {
                    font_size: size::SMALL,
                    color: Color::SecondaryText,
                    max_lines: 1,
                    text: person.1.to_string(),
                }
            }
        }
    }
}
