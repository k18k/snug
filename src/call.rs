//! Voice and video calls, on a screen of the app itself. A call goes on when the user leaves its screen; what
//! makes it is in live.rs.

use std::cell::RefCell;

use matrix_rtc_call::{CallEnd, CallStatus};
use matrix_sdk::{Room, ruma::events::StateEventType};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use uxide::prelude::*;

use crate::{
    error::{Error, explain},
    live::Live,
    media::Avatar,
    rooms,
    ui::{INK, LIME, SOFT, size, space},
};

const MICROPHONE: &str =
    "M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3Z M5 11a7 7 0 0 0 14 0 M12 18v3";
const MUTED: &str = "M9 9v2a3 3 0 0 0 5 2 M15 10V6a3 3 0 0 0-6-1 M5 11a7 7 0 0 0 11 6 M19 11a7 7 0 0 1-1 4 M12 18v3 M4 4l16 16";
const SPEAKER: &str = "M4 10v4h3l5 4V6l-5 4Z M15.5 9.5a4 4 0 0 1 0 5 M18 7a8 8 0 0 1 0 10";
const BUTTON: f64 = 68.0;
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
    Leave,
}

/// The one call of the phone.
#[derive(Clone, Copy)]
struct Current {
    room: Signal<Option<Room>>,
    stage: Signal<Stage>,
    muted: Signal<bool>,
    speaker: Signal<bool>,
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
            current.room.set(Some(room.clone()));
            match hold(current, &room, (kind, answered), &mut orders).await {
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
    let live = Live::join(room, kind).await?;
    let mut status = live.status();
    let end = loop {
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
            order = orders.recv() => match order {
                Some(Order::Mute(muted)) => {
                    live.mute(muted).await?;
                    current.muted.set(muted);
                }
                Some(Order::Speaker(on)) => {
                    live.speaker(on);
                    current.speaker.set(on);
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
            Start { room: shown.get() }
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
fn Start(room: Room) -> impl IntoView {
    let room = stored(room);
    header_action(icons::PHONE, "Voice call", move || open(room.get(), Kind::Voice));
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
    let client = room.client();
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
    ux! {
        View {
            grow: 1,
            padding: space::L,
            background: Color::Background,
            align: Align::Center,
            View {
                grow: 1,
                gap: space::M,
                align: Align::Center,
                justify: Justify::Center,
                Avatar { client: client, name: name, picture: picture, size: 128 }
                Text { font_size: size::TITLE, weight: Weight::Semibold, text: move || name.get() }
                Text {
                    font_size: size::BODY,
                    color: Color::SecondaryText,
                    text: move || line.get(),
                }
            }
            Row {
                gap: space::L,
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
                        Icon { path: icons::PHONE, size: 28, color: Color::Background }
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
