//! Pictures from the server, also encrypted ones.

use std::rc::Rc;

use matrix_sdk::{
    Client,
    media::{MediaFileHandle, MediaFormat, MediaRequestParameters, MediaThumbnailSettings},
    ruma::{
        OwnedMxcUri,
        events::room::{ImageInfo, MediaSource},
        uint,
    },
};
use uxide::prelude::*;

use crate::{
    error::{Error, explain},
    ui::{RADIUS, SOFT, size, space},
};

/// Fetches and decrypts something into a file that is deleted with the handle.
pub async fn load(
    client: &Client,
    source: MediaSource,
    format: MediaFormat,
    mime: &str,
) -> Result<MediaFileHandle, Error> {
    let request = MediaRequestParameters { source, format };
    let folder = uxide::cache_dir().map(|folder| folder.to_string_lossy().into_owned());
    Ok(client
        .media()
        .get_media_file(&request, None, &mime.parse()?, true, folder)
        .await?)
}

/// The address of a loaded file for an `Image`.
pub fn address(file: &MediaFileHandle) -> String {
    format!("file://{}", file.path().display())
}

/// The picture of a person or a room, or the first letter of the name.
#[component]
pub fn Avatar(
    client: Client,
    name: Signal<String>,
    picture: Signal<Option<OwnedMxcUri>>,
    size: f64,
) -> impl IntoView {
    let file = signal(None::<Rc<MediaFileHandle>>);
    let picture = memo(move || picture.get());
    let client = stored(client);
    effect(move || {
        file.set(None);
        let Some(wanted) = picture.get() else { return };
        spawn(async move {
            let format =
                MediaFormat::Thumbnail(MediaThumbnailSettings::new(uint!(192), uint!(192)));
            let loaded = load(
                &client.get(),
                MediaSource::Plain(wanted.clone()),
                format,
                "image/*",
            )
            .await;
            // Without the picture the letter stays; a row may show somebody else by now.
            if picture.get_untracked() == Some(wanted) {
                file.set(loaded.ok().map(Into::into));
            }
        });
    });
    let source = memo(move || file.with(|file| file.as_deref().map(address)));
    ux! {
        Layers {
            width: size,
            height: size,
            corner_radius: size / 2.0,
            background: SOFT,
            View {
                width: size,
                height: size,
                align: Align::Center,
                justify: Justify::Center,
                Text {
                    font_size: size * 0.4,
                    max_scale: 1,
                    weight: Weight::Semibold,
                    color: Color::SecondaryText,
                    text: move || {
                        name.with(|name| {
                            name.trim_start_matches(['@', '#'])
                                .chars()
                                .next()
                                .map(|c| c.to_uppercase().to_string())
                                .unwrap_or_default()
                        })
                    },
                }
            }
            if let Some(source) = source.get() {
                Image {
                    source: source,
                    width: size,
                    height: size,
                    corner_radius: size / 2.0,
                    alt: "",
                }
            }
        }
    }
}

#[derive(Clone)]
struct LoadedFile(Rc<MediaFileHandle>);

impl PartialEq for LoadedFile {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// A picture in a conversation. A tap shows all of it.
#[component]
pub fn Picture(
    client: Client,
    source: MediaSource,
    name: String,
    info: Option<Box<ImageInfo>>,
) -> impl IntoView {
    const WIDEST: f64 = 240.0;
    const HIGHEST: f64 = 320.0;
    let known = info.as_ref().and_then(|info| {
        Some((
            u64::from(info.width?) as f64,
            u64::from(info.height?) as f64,
        ))
    });
    let (width, height) = known
        .filter(|(width, height)| *width > 0.0 && *height > 0.0)
        .unwrap_or((4.0, 3.0));
    let scale = (WIDEST / width).min(HIGHEST / height);
    let (width, height) = (width * scale, height * scale);
    let small = info
        .and_then(|info| info.thumbnail_source)
        .unwrap_or_else(|| source.clone());
    let whole = stored((client.clone(), source, name.clone()));
    ux! {
        View {
            width: width,
            height: height,
            label: name.clone(),
            on_click: move || {
                let (client, source, name) = whole.get();
                let title = name.clone();
                push(&title, move || ux! {
                    Viewer { client: client.clone(), source: source.clone(), name: name.clone() }
                })
            },
            Loaded { client: client, source: small, name: name, width: width, height: height }
        }
    }
}

/// One picture on the whole screen.
#[component]
fn Viewer(client: Client, source: MediaSource, name: String) -> impl IntoView {
    let file = stored((client.clone(), source.clone(), name.clone()));
    header_action(icons::SHARE, "Share", move || {
        let (client, source, name) = file.get();
        spawn(async move { share_media(&client, source, &name, "image/*").await })
    });
    ux! {
        View {
            grow: 1,
            background: Color::Background,
            justify: Justify::Center,
            Loaded {
                client: client,
                source: source,
                name: name,
                width: window_size().width,
                height: window_size().height * 0.7,
            }
        }
    }
}

#[component]
fn Loaded(
    client: Client,
    source: MediaSource,
    name: String,
    width: f64,
    height: f64,
) -> impl IntoView {
    let file = signal(Load::<LoadedFile>::Loading);
    spawn(async move {
        file.set(
            match load(&client, source, MediaFormat::File, "image/*").await {
                Ok(loaded) => Load::Ready(LoadedFile(Rc::new(loaded))),
                Err(error) => Load::Failed(explain(&error)),
            },
        );
    });
    ux! {
        View {
            width: width,
            height: height,
            corner_radius: RADIUS,
            background: SOFT,
            align: Align::Center,
            justify: Justify::Center,
            match file.get() {
                Load::Loading => { Spinner { label: "Loading the picture" } }
                Load::Failed(error) => {
                    View {
                        padding: space::M,
                        Text {
                            font_size: size::SMALL,
                            color: Color::SecondaryText,
                            align: Align::Center,
                            "{error}"
                        }
                    }
                }
                Load::Ready(loaded) => {
                    Image {
                        source: address(&loaded.0),
                        width: width,
                        height: height,
                        corner_radius: RADIUS,
                        alt: name.clone(),
                    }
                }
            }
        }
    }
}

/// Hands a file to the share sheet of the system, which can also save it.
pub async fn share_media(client: &Client, source: MediaSource, name: &str, mime: &str) {
    let request = MediaRequestParameters {
        source,
        format: MediaFormat::File,
    };
    match client.media().get_media_content(&request, true).await {
        Ok(bytes) => share_file(name, mime, bytes),
        Err(error) => alert("The file did not load", &explain(&error.into())),
    }
}
