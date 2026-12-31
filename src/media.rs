//! Pictures from the server, also encrypted ones.

use matrix_sdk::{
    Client,
    media::{MediaFileHandle, MediaFormat, MediaRequestParameters, MediaThumbnailSettings},
    ruma::{OwnedMxcUri, events::room::MediaSource, uint},
};
use uxide::prelude::*;

use crate::{error::Error, ui::SOFT};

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
    let file = signal(None::<std::rc::Rc<MediaFileHandle>>);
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
