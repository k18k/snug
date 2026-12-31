//! Where messages are written.

use matrix_sdk::{
    attachment::{AttachmentInfo, BaseFileInfo, BaseImageInfo},
    reqwest::Url,
    room::edit::EditedContent,
    ruma::{
        OwnedEventId, UInt,
        events::room::message::{RoomMessageEventContent, RoomMessageEventContentWithoutRelation},
    },
};
use matrix_sdk_ui::timeline::{AttachmentConfig, TimelineEventItemId};
use uxide::prelude::*;

use crate::{
    error::{Error, explain},
    room::Chat,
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
        batch(|| {
            text.set(String::new());
            draft.set(Draft::New);
        });
        spawn(async move {
            let timeline = chat.get().timeline;
            let content = RoomMessageEventContentWithoutRelation::text_plain(&message);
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
    let attach = move |file: PickedFile| {
        spawn(async move {
            if let Err(error) = send_file(&chat.get(), file).await {
                alert("The file was not sent", &explain(&error));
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
                        height: move || text.with(|text| field_height(text)),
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
                }
            }
        }
    }
}

/// As high as the text, up to six lines; then the field scrolls. On iOS Uxide gives every field with
/// several lines the height of three, and says nothing of how many there are, so this estimates.
fn field_height(text: &str) -> f64 {
    const LINE: f64 = 22.0;
    const LETTER: f64 = 8.0;
    // Beside the field there are its own padding and the two buttons with their gaps.
    let width = window_size().width - 4.0 * space::M - 2.0 * (HEIGHT + space::S);
    let lines = text.split('\n').map(|line| {
        (line.chars().count() as f64 * LETTER / width)
            .ceil()
            .max(1.0)
    });
    lines.sum::<f64>().min(6.0) * LINE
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
async fn send_file(chat: &Chat, file: PickedFile) -> Result<(), Error> {
    let path = Url::parse(&file.url)?
        .to_file_path()
        .map_err(|()| "This file is not on the phone.")?;
    let size = UInt::try_from(file.size).ok();
    let mut config = AttachmentConfig::default();
    config.info = Some(match imagesize::size(&path) {
        Ok(picture) => AttachmentInfo::Image(BaseImageInfo {
            width: UInt::try_from(picture.width).ok(),
            height: UInt::try_from(picture.height).ok(),
            size,
            ..Default::default()
        }),
        Err(_) => AttachmentInfo::File(BaseFileInfo { size }),
    });
    Ok(chat
        .timeline
        .send_attachment(path, file.mime.parse()?, config)
        .await?)
}
