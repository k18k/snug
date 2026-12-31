//! Voice and video calls, on a screen of the app itself. A call goes on when the user leaves its screen; what
//! makes it is in live.rs.

use std::cell::RefCell;

use matrix_rtc_call::{CallEnd, CallStatus};
use matrix_sdk::{Room, ruma::events::StateEventType};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use uxide::{prelude::*, video::VideoFeed};

use crate::{
    error::{Error, explain},
    live::{LATER, Live, Picture},
    media::Avatar,
    rooms,
    ui::{INK, LIME, SOFT, size, space},
};

const MICROPHONE: &str =
    "M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3Z M5 11a7 7 0 0 0 14 0 M12 18v3";
const MUTED: &str = "M9 9v2a3 3 0 0 0 5 2 M15 10V6a3 3 0 0 0-6-1 M5 11a7 7 0 0 0 11 6 M19 11a7 7 0 0 1-1 4 M12 18v3 M4 4l16 16";
const VIDEO: &str =
    "M4 7h10a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1Z M15 11l6-3v8l-6-3";
const TURN: &str = "M4 12a8 8 0 0 1 14-5l2 2 M20 4v5h-5 M20 12a8 8 0 0 1-14 5l-2-2 M4 20v-5h5";
const SPEAKER: &str = "M4 10v4h3l5 4V6l-5 4Z M15.5 9.5a4 4 0 0 1 0 5 M18 7a8 8 0 0 1 0 10";
const BUTTON: f64 = 60.0;
/// How long the end of a call stays on the screen, in milliseconds.
const GOODBYE: u32 = 1500;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Voice,
    Video,
}

#[derive(Clone, PartialEq)]
enum Stage {
    Connecting,
    Calling,
    /// Since this time, in milliseconds.
    Talking(u64),
    Reconnecting,
    Over(String),
    /// Stays on the screen until the user leaves it.
    Failed(String),
}

enum Order {
    Join {
        room: Room,
        kind: Kind,
        answered: bool,
    },
    Mute(bool),
    Speaker(bool),
    Camera(bool),
    TurnCamera,
    Leave,
}

/// The one call of the phone.
#[derive(Clone, Copy)]
struct Current {
    room: Signal<Option<Room>>,
    stage: Signal<Stage>,
    muted: Signal<bool>,
    speaker: Signal<bool>,
    camera: Signal<bool>,
    /// Which of the two cameras.
    front: Signal<bool>,
    own: Signal<Option<VideoFeed>>,
    pictures: Signal<Vec<Picture>>,
}

impl Current {
    fn has(self, room: &Room) -> bool {
        let is_it = |open: &Room| open.room_id() == room.room_id();
        self.room.with(|open| open.as_ref().is_some_and(is_it))
    }
}

thread_local! {
    static CURRENT: RefCell<Option<(Current, UnboundedSender<Order>)>> = const { RefCell::new(None) };
}

fn current() -> Option<Current> {
    CURRENT.with_borrow(|current| current.as_ref().map(|(current, _)| *current))
}

fn order(order: Order) {
    CURRENT.with_borrow(|current| {
        if let Some((_, orders)) = current {
            let _ = orders.send(order);
        }
    });
}

/// Calls belong to the app and not to a screen. Goes into its first component.
pub fn keep_calls() {
    let current = Current {
        room: signal(None),
        stage: signal(Stage::Connecting),
        muted: signal(false),
        speaker: signal(false),
        camera: signal(false),
        front: signal(true),
        own: signal(None),
        pictures: signal(Vec::new()),
    };
    let (sender, mut orders) = unbounded_channel();
    CURRENT.set(Some((current, sender)));
    keep_screen_on(move || current.room.with(Option::is_some));
    spawn(async move {
        while let Some(order) = orders.recv().await {
            let Order::Join {
                room,
                kind,
                answered,
            } = order
            else {
                continue;
            };
            current.stage.set(Stage::Connecting);
            current.muted.set(false);
            current.speaker.set(false);
            current.front.set(true);
            current.room.set(Some(room.clone()));
            let end = hold(current, &room, (kind, answered), &mut orders).await;
            current.camera.set(false);
            current.own.set(None);
            current.pictures.set(Vec::new());
            match end {
                Ok(words) => {
                    current.stage.set(Stage::Over(words));
                    sleep(GOODBYE).await;
                }
                Err(error) => current.stage.set(Stage::Failed(explain(&error))),
            }
            current.room.set(None);
        }
    });
}

/// Joins and stays until the end of the call. Says how it ended.
async fn hold(
    current: Current,
    room: &Room,
    (kind, answered): (Kind, bool),
    orders: &mut UnboundedReceiver<Order>,
) -> Result<String, Error> {
    if answered {
        see_the_caller(room).await?;
    }
    let mut live = Live::join(room, kind).await?;
    let mut status = live.status();
    let mut people = live.people();
    if kind == Kind::Video {
        live.speaker(true);
        current.speaker.set(true);
        film(current, &mut live, true).await;
    }
    let end = loop {
        let pictures = live.pictures();
        // A new list makes new elements, which would begin with nothing.
        if current.pictures.with_untracked(|shown| *shown != pictures) {
            current.pictures.set(pictures);
        }
        let now = status.borrow_and_update().clone();
        match now {
            CallStatus::Connecting => current.stage.set(Stage::Connecting),
            CallStatus::Calling { .. } => current.stage.set(Stage::Calling),
            CallStatus::Connected { degraded: true, .. } => current.stage.set(Stage::Reconnecting),
            CallStatus::Connected { since_ms, .. } => current.stage.set(Stage::Talking(since_ms)),
            CallStatus::Ended { reason } => break words(&reason),
        }
        tokio::select! {
            changed = status.changed() => if changed.is_err() {
                break words(&CallEnd::Left);
            },
            _ = people.changed() => {}
            () = tokio::time::sleep(LATER) => {}
            order = orders.recv() => match order {
                Some(Order::Mute(muted)) => {
                    live.mute(muted).await?;
                    current.muted.set(muted);
                }
                Some(Order::Speaker(on)) => {
                    live.speaker(on);
                    current.speaker.set(on);
                }
                Some(Order::Camera(on)) => film(current, &mut live, on).await,
                Some(Order::TurnCamera) => {
                    current.front.set(!current.front.get_untracked());
                    film(current, &mut live, true).await;
                }
                Some(Order::Leave) | None => break words(&CallEnd::Left),
                // One call at a time.
                Some(Order::Join { .. }) => {}
            },
        }
    };
    current.stage.set(Stage::Over(end.clone()));
    live.leave().await?;
    Ok(end)
}

/// Turns the camera on or off. The call goes on without one.
async fn film(current: Current, live: &mut Live, on: bool) {
    let filmed = if on {
        live.film(current.front.get_untracked()).await.map(Some)
    } else {
        live.stop_filming().await.map(|()| None)
    };
    let own = filmed.unwrap_or_else(|error| {
        alert("No camera", &explain(&error));
        None
    });
    current.camera.set(own.is_some());
    current.own.set(own);
}

fn words(end: &CallEnd) -> String {
    match end {
        CallEnd::Declined => "Declined",
        CallEnd::Unanswered => "No answer",
        CallEnd::RingNotSent => "The call did not go out",
        CallEnd::Empty => "Nobody is there any more",
        CallEnd::ConnectionClosed { .. } => "The connection was lost",
        CallEnd::Left | CallEnd::OthersLeft | CallEnd::SlotClosed => "The call has ended",
    }
    .into()
}

/// The buttons that start a call, and a line to join the one that runs.
#[component]
pub fn Calls(room: Room) -> impl IntoView {
    let running = signal(room.has_active_room_call());
    let allowed = signal(false);
    let shown = stored(room.clone());
    let joined = memo({
        let room = room.clone();
        move || current().is_some_and(|current| current.has(&room))
    });
    spawn(async move {
        let mut changes = room.subscribe_info();
        loop {
            running.set(room.has_active_room_call());
            allowed.set(room.power_levels().await.is_ok_and(|levels| {
                levels.user_can_send_state(room.own_user_id(), StateEventType::CallMember)
            }));
            if changes.next().await.is_none() {
                return;
            }
        }
    });
    ux! {
        if allowed.get() {
            Start { room: shown.get(), kind: Kind::Video }
            Start { room: shown.get(), kind: Kind::Voice }
            if running.get() {
                Row {
                    padding: space::M,
                    gap: space::M,
                    align: Align::Center,
                    background: LIME,
                    on_click: move || open(shown.get(), Kind::Voice),
                    Icon { path: icons::PHONE, size: 22, color: INK }
                    if joined.get() {
                        Text { grow: 1, font_size: size::BODY, color: INK, "Your call" }
                        Text {
                            font_size: size::BODY,
                            weight: Weight::Semibold,
                            color: INK,
                            "Back to it"
                        }
                    } else {
                        Text { grow: 1, font_size: size::BODY, color: INK, "A call is going on" }
                        Text { font_size: size::BODY, weight: Weight::Semibold, color: INK, "Join" }
                    }
                }
            }
        }
    }
}

#[component]
fn Start(room: Room, kind: Kind) -> impl IntoView {
    let (icon, name) = match kind {
        Kind::Voice => (icons::PHONE, "Voice call"),
        Kind::Video => (VIDEO, "Video call"),
    };
    let room = stored(room);
    header_action(icon, name, move || open(room.get(), kind));
    ux! {}
}

/// Whether the user is in the call of this room.
pub fn is_open(room: &Room) -> bool {
    current().is_some_and(|current| uxide::untrack(|| current.has(room)))
}

pub fn open(room: Room, kind: Kind) {
    show(room, kind, false);
}

/// The user has said yes to a call that rang, so nothing asks them again.
pub fn answer(room: Room, kind: Kind) {
    show(room, kind, true);
}

fn show(room: Room, kind: Kind, answered: bool) {
    if !is_open(&room) {
        order(Order::Join {
            room: room.clone(),
            kind,
            answered,
        });
    }
    hide_keyboard();
    push("Call", move || ux! { Call { room: room } });
}

/// The app was behind while the phone rang, and has not heard of the call yet. Joining without knowing the
/// others would ring at the caller instead.
async fn see_the_caller(room: &Room) -> Result<(), Error> {
    for _ in 0..100 {
        if room.has_active_room_call() {
            return Ok(());
        }
        sleep(100).await;
    }
    Err("Nobody is there any more.".into())
}

#[component]
fn Call(room: Room) -> impl IntoView {
    let current = current().expect("the app keeps calls");
    let client = stored(room.client());
    let name = signal(rooms::name(&room));
    let picture = signal(room.avatar_url());
    let now = signal(timestamp());
    spawn(async move {
        loop {
            sleep(500).await;
            now.set(timestamp());
        }
    });
    let line = memo(move || match current.stage.get() {
        Stage::Connecting => "Connecting…".to_owned(),
        Stage::Calling => "Calling…".to_owned(),
        Stage::Reconnecting => "Connecting again…".to_owned(),
        Stage::Talking(since) => {
            let seconds = (now.get() as u64).saturating_sub(since) / 1000;
            format!("{}:{:02}", seconds / 60, seconds % 60)
        }
        Stage::Over(words) | Stage::Failed(words) => words,
    });
    // The call is over: back to where the user was.
    let was_there = std::cell::Cell::new(false);
    effect(move || {
        let is_there = current.room.with(Option::is_some);
        let failed = || {
            current
                .stage
                .with(|stage| matches!(stage, Stage::Failed(_)))
        };
        if was_there.replace(is_there) && !is_there && !uxide::untrack(failed) {
            pop();
        }
    });
    let pictures = current.pictures;
    let is_seen = memo(move || !pictures.with(Vec::is_empty));
    ux! {
        Layers {
            grow: 1,
            background: move || {
                if is_seen.get() {
                    INK
                } else {
                    Color::Background
                }
            },
            if is_seen.get() {
                Pictures { pictures: pictures }
            }
            View {
                grow: 1,
                padding: space::L,
                if let Some(own) = current.own.get() {
                    Row {
                        align: Align::Start,
                        View { grow: 1 }
                        View {
                            width: 100,
                            height: 150,
                            corner_radius: 14,
                            VideoFrames {
                                feed: own,
                                mirrored: move || current.front.get(),
                                grow: 1,
                                label: "You",
                            }
                        }
                    }
                }
                View {
                    grow: 1,
                    gap: space::M,
                    align: Align::Center,
                    justify: Justify::Center,
                    if !is_seen.get() {
                        Avatar { client: client.get(), name: name, picture: picture, size: 128 }
                        Text {
                            font_size: size::TITLE,
                            weight: Weight::Semibold,
                            text: move || name.get(),
                        }
                        Text {
                            font_size: size::BODY,
                            color: Color::SecondaryText,
                            text: move || line.get(),
                        }
                    }
                }
                Row {
                    gap: space::S,
                    justify: Justify::Center,
                    padding_bottom: space::L,
                    Round {
                        icon: SPEAKER,
                        on_icon: SPEAKER,
                        name: "Speaker",
                        on_name: "Speaker off",
                        on: current.speaker,
                        on_click: move || order(Order::Speaker(!current.speaker.get_untracked())),
                    }
                    Round {
                        icon: VIDEO,
                        on_icon: VIDEO,
                        name: "Camera",
                        on_name: "Camera off",
                        on: current.camera,
                        on_click: move || order(Order::Camera(!current.camera.get_untracked())),
                    }
                    if current.camera.get() {
                        Round {
                            icon: TURN,
                            on_icon: TURN,
                            name: "Other camera",
                            on_name: "Other camera",
                            on: signal(false),
                            on_click: || order(Order::TurnCamera),
                        }
                    }
                    Round {
                        icon: MICROPHONE,
                        on_icon: MUTED,
                        name: "Mute",
                        on_name: "Unmute",
                        on: current.muted,
                        on_click: move || order(Order::Mute(!current.muted.get_untracked())),
                    }
                    View {
                        width: BUTTON,
                        height: BUTTON,
                        corner_radius: BUTTON / 2.0,
                        background: Color::Danger,
                        align: Align::Center,
                        justify: Justify::Center,
                        label: "Hang up",
                        on_click: || order(Order::Leave),
                        View {
                            rotate: 135.0,
                            Icon { path: icons::PHONE, size: 26, color: Color::Background }
                        }
                    }
                }
            }
        }
    }
}

/// The others, two in a row, and a single one on the whole screen.
#[component]
fn Pictures(pictures: Signal<Vec<Picture>>) -> impl IntoView {
    ux! {
        View {
            grow: 1,
            gap: 2,
            for pair in pictures.with(|pictures| {
                let row = if pictures.len() > 3 { 2 } else { 1 };
                pictures
                    .chunks(row)
                    .map(<[Picture]>::to_vec)
                    .collect::<Vec<_>>()
            }) {
                Row {
                    grow: 1,
                    gap: 2,
                    for picture in pair {
                        VideoFrames {
                            feed: picture.feed.clone(),
                            whole: picture.is_screen,
                            grow: 1,
                            label: picture.user.clone(),
                        }
                    }
                }
            }
        }
    }
}

/// A button that stays pressed.
#[component]
fn Round(
    icon: &'static str,
    on_icon: &'static str,
    name: &'static str,
    on_name: &'static str,
    on: Signal<bool>,
    on_click: Handler,
) -> impl IntoView {
    ux! {
        View {
            width: BUTTON,
            height: BUTTON,
            corner_radius: BUTTON / 2.0,
            background: move || if on.get() { LIME } else { SOFT },
            align: Align::Center,
            justify: Justify::Center,
            label: move || if on.get() { on_name } else { name },
            on_click: move || on_click.run(),
            if on.get() {
                Icon { path: on_icon, size: 28, color: INK }
            } else {
                Icon { path: icon, size: 28 }
            }
        }
    }
}
