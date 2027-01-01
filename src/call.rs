//! Voice and video calls, on a screen of the app itself. A call goes on when the user leaves its screen; what
//! makes it is in live.rs.

use std::{
    cell::{Cell, RefCell},
    pin::pin,
    time::Duration,
};

use matrix_sdk::{Room, ruma::events::StateEventType};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use uxide::{prelude::*, ringing::Ringing, video::VideoFeed};

use crate::{
    classic::{self, Invitation},
    error::{Error, explain},
    live::{self, LATER, Live, Picture, State},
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
/// How long it may take to join.
const PATIENCE: Duration = Duration::from_secs(40);
const OVER: &str = "The call has ended";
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

thread_local! {
    /// The answered call that the system shows too.
    static RUNG: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The user has hung up before the app was ready to join.
    static GIVEN_UP: Cell<bool> = const { Cell::new(false) };
}

/// The user has answered a call that rang, and the app will open at it.
pub async fn rung(id: &str) {
    GIVEN_UP.set(false);
    RUNG.set(Some(id.to_owned()));
    for _ in 0..60 {
        sleep(500).await;
        if !is_rung(id) || is_running() {
            return;
        }
    }
    // The app did not get there, and the system should not show a call for ever.
    RUNG.set(None);
    Ringing::stop(id.to_owned()).run();
}

pub fn is_rung(id: &str) -> bool {
    RUNG.with_borrow(|rung| rung.as_deref() == Some(id))
}

/// Whether the phone is in a call. Follows it.
pub fn is_running() -> bool {
    current().is_some_and(|current| current.room.with(Option::is_some))
}

/// The user has hung up on a screen of the system.
pub fn hang_up(id: &str) {
    if is_rung(id) {
        RUNG.set(None);
        GIVEN_UP.set(true);
        order(Order::Leave);
    }
}

pub fn mute(id: &str, on: bool) {
    if is_rung(id) {
        order(Order::Mute(on));
    }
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
            let rung = RUNG.with_borrow(Clone::clone);
            let end = hold(current, &room, (kind, answered), &mut orders).await;
            if let Some(id) = rung {
                // The next one may ring already.
                if is_rung(&id) {
                    RUNG.set(None);
                }
                Ringing::stop(id).run();
            }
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

/// Joins the call that runs or rings, or begins one.
async fn join(room: &Room, kind: Kind, answered: bool) -> Result<Live, Error> {
    let invitation = if answered {
        see_the_caller(room).await?
    } else if live::is_there(room) {
        None
    } else {
        // Both may have called at once.
        classic::waiting(room).await?
    };
    Live::join(room, kind, invitation).await
}

/// Joins and stays until the end of the call. Says how it ended.
async fn hold(
    current: Current,
    room: &Room,
    (kind, answered): (Kind, bool),
    orders: &mut UnboundedReceiver<Order>,
) -> Result<String, Error> {
    let mut is_muted = false;
    let joined = {
        let mut joining = pin!(tokio::time::timeout(PATIENCE, join(room, kind, answered)));
        loop {
            tokio::select! {
                joined = &mut joining => break joined,
                // The user may hang up before it connects.
                order = orders.recv() => match order {
                    Some(Order::Leave) | None => return Ok(OVER.to_owned()),
                    Some(Order::Mute(muted)) => is_muted = muted,
                    Some(_) => {}
                },
            }
        }
    };
    let mut live = joined.map_err(|_| "The call did not connect.")??;
    if is_muted {
        live.mute(true).await?;
        current.muted.set(true);
    }
    if kind == Kind::Video {
        live.speaker(true);
        current.speaker.set(true);
    }
    // iOS gives no camera to an app behind the lock or behind its own screen for calls.
    let mut wants_camera = kind == Kind::Video;
    let end = loop {
        if wants_camera && uxide::untrack(app_active) {
            wants_camera = false;
            film(current, &mut live, true).await;
        }
        let pictures = live.pictures();
        // A new list makes new elements, which would begin with nothing.
        if current.pictures.with_untracked(|shown| *shown != pictures) {
            current.pictures.set(pictures);
        }
        match live.state() {
            State::Connecting => current.stage.set(Stage::Connecting),
            State::Calling => current.stage.set(Stage::Calling),
            State::Talking { is_weak: true, .. } => current.stage.set(Stage::Reconnecting),
            State::Talking { since, .. } => current.stage.set(Stage::Talking(since)),
            State::Over(words) => break words.to_owned(),
        }
        tokio::select! {
            goes_on = live.changed() => if !goes_on {
                break OVER.to_owned();
            },
            () = tokio::time::sleep(LATER) => {}
            order = orders.recv() => match order {
                Some(Order::Mute(muted)) => if muted != current.muted.get_untracked() {
                    live.mute(muted).await?;
                    current.muted.set(muted);
                    if let Some(id) = RUNG.with_borrow(Clone::clone) {
                        Ringing::mute(id, muted).run();
                    }
                }
                Some(Order::Speaker(on)) => {
                    live.speaker(on);
                    current.speaker.set(on);
                }
                Some(Order::Camera(on)) => {
                    wants_camera = false;
                    film(current, &mut live, on).await;
                }
                Some(Order::TurnCamera) => {
                    current.front.set(!current.front.get_untracked());
                    film(current, &mut live, true).await;
                }
                Some(Order::Leave) | None => break OVER.to_owned(),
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
            let levels = room.power_levels().await;
            let may_join = levels.is_ok_and(|levels| {
                levels.user_can_send_state(room.own_user_id(), StateEventType::CallMember)
            });
            // Two people can always call each other in the old way.
            allowed.set(may_join || classic::is_for_two(&room));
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
    if !GIVEN_UP.take() {
        show(room, kind, true);
    }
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
async fn see_the_caller(room: &Room) -> Result<Option<Invitation>, Error> {
    for turn in 0..100 {
        if live::is_there(room) {
            return Ok(None);
        }
        // Or they call in the old way, and the server has to be asked for that.
        if turn % 10 == 0
            && let Ok(Some(invitation)) = classic::waiting(room).await
        {
            return Ok(Some(invitation));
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
                        // Once it is over, the button leaves the screen.
                        on_click: move || if current.room.with_untracked(Option::is_some) {
                            order(Order::Leave);
                        } else {
                            pop();
                        },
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
