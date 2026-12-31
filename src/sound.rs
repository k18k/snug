//! Sounds, voice messages and films: playing and recording them.

use std::rc::Rc;

use matrix_sdk::{
    Client,
    media::{MediaFileHandle, MediaFormat},
    ruma::events::room::MediaSource,
};
use uxide::{prelude::*, recording::Recording};

use crate::{
    error::explain,
    media::{address, load},
    ui::{Fixed, Notice, Waiting, size, space},
};

pub const PLAY: &str = "M7 4v16l13-8Z";
const PAUSE: &str = "M8 5v14 M16 5v14";

/// One sound in a conversation. It is loaded when somebody wants to hear it.
#[component]
pub fn Sound(client: Client, source: MediaSource, mime: String, name: String) -> impl IntoView {
    let file = signal(None::<Fixed<Rc<MediaFileHandle>>>);
    let busy = signal(false);
    let from = stored((client, source, mime));
    let fetch = move || {
        crate::action::run(busy, "The sound did not load", async move {
            let (client, source, mime) = from.get();
            let loaded = load(&client, source, MediaFormat::File, &mime).await?;
            file.set(Some(Fixed(Rc::new(loaded))));
            Ok(())
        });
    };
    ux! {
        Row {
            gap: space::S,
            align: Align::Center,
            if let Some(Fixed(file)) = file.get() {
                Playing { file: Fixed(file) }
            } else if busy.get() {
                Spinner { label: "Loading the sound" }
            } else {
                IconButton { icon: PLAY, label: "Play", on_click: fetch }
            }
            Text { font_size: size::BODY, max_lines: 1, "{name}" }
        }
    }
}

#[component]
fn Playing(file: Fixed<Rc<MediaFileHandle>>) -> impl IntoView {
    let sound = player(address(&file.0));
    // The file is deleted with its handle.
    let _file = stored(file);
    sound.play();
    ux! {
        if sound.is_playing() {
            IconButton { icon: PAUSE, label: "Pause", on_click: move || sound.toggle() }
        } else {
            IconButton { icon: PLAY, label: "Play", on_click: move || sound.toggle() }
        }
        Text {
            font_size: size::SMALL,
            color: Color::SecondaryText,
            text: move || length(sound.duration().unwrap_or_default() - sound.position()),
        }
    }
}

/// Minutes and seconds.
pub fn length(seconds: f64) -> String {
    let seconds = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// A film on the whole screen.
#[component]
pub fn Film(client: Client, source: MediaSource, mime: String) -> impl IntoView {
    let file = signal(Load::<Fixed<Rc<MediaFileHandle>>>::Loading);
    spawn(async move {
        file.set(
            match load(&client, source, MediaFormat::File, &mime).await {
                Ok(loaded) => Load::Ready(Fixed(Rc::new(loaded))),
                Err(error) => Load::Failed(explain(&error)),
            },
        );
    });
    ux! {
        View {
            grow: 1,
            background: Color::Background,
            match file.get() {
                Load::Loading => { Waiting {} }
                Load::Failed(error) => {
                    Notice { icon: icons::ALERT, title: "The film did not load", text: error }
                }
                Load::Ready(Fixed(file)) => {
                    Video { source: address(&file), controls: true, autoplay: true, grow: 1 }
                }
            }
        }
    }
}

/// A recording that runs, with a way to send it and one to throw it away.
#[component]
pub fn Recorder(on_done: DoneRecording) -> impl IntoView {
    let recording = signal(None::<Recording>);
    let seconds = signal(0_u32);
    let done = stored(on_done);
    spawn(async move {
        match record_audio().await {
            Ok(running) => recording.set(Some(running)),
            Err(reason) => {
                alert("No recording", &reason);
                return (done.get().0)(None);
            }
        }
        loop {
            sleep(1_000).await;
            seconds.update(|seconds| *seconds += 1);
        }
    });
    let cancel = move || {
        if let Some(recording) = recording.get() {
            recording.cancel();
        }
        (done.get().0)(None);
    };
    let send = move || {
        spawn(async move {
            let Some(recording) = recording.get() else {
                return;
            };
            match recording.stop().await {
                Ok(file) => (done.get().0)(Some((file, seconds.get_untracked()))),
                Err(reason) => {
                    alert("No recording", &reason);
                    (done.get().0)(None);
                }
            }
        })
    };
    ux! {
        Row {
            gap: space::M,
            align: Align::Center,
            Icon { path: MICROPHONE, color: Color::Danger }
            Text { grow: 1, font_size: size::BODY, text: move || length(seconds.get().into()) }
            Button { on_click: cancel, "Cancel" }
            Button { on_click: send, "Send the recording" }
        }
    }
}

pub const MICROPHONE: &str =
    "M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3Z M5 11a7 7 0 0 0 14 0 M12 18v3";

/// The recording with its length in seconds, or nothing.
#[derive(Clone)]
pub struct DoneRecording(Rc<dyn Fn(Option<(PickedFile, u32)>)>);

impl<F: Fn(Option<(PickedFile, u32)>) + 'static> From<F> for DoneRecording {
    fn from(done: F) -> Self {
        Self(Rc::new(done))
    }
}
