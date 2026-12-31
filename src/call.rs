//! Voice and video calls. Element Call makes them, in a web view: sound, picture and their
//! encryption are its work (MatrixRTC over LiveKit). The widget driver of the SDK gives it what it
//! needs of the room.

use std::{cell::RefCell, sync::Arc};

use matrix_sdk::{
    Room,
    ruma::{
        OwnedRoomId, TransactionId,
        events::{MessageLikeEventType, StateEventType},
    },
    widget::{
        Capabilities, CapabilitiesProvider, ClientProperties, EncryptionSystem, Filter, Intent,
        MessageLikeEventFilter, VirtualElementCallWidgetConfig, VirtualElementCallWidgetProperties,
        WidgetDriver, WidgetSettings,
    },
};
use serde::Deserialize;
use uxide::prelude::*;

use crate::{
    error::{Error, explain},
    ui::{Fixed, INK, LIME, Notice, Waiting, size, space},
};

const ELEMENT_CALL: &str = app_value!("element_call");
/// Element Call talks with the page around it. Here that is the same page, which hears its own words
/// too and passes on only those that are for the app.
const BRIDGE: &str = "
    if (!window.isBridged) {
        window.isBridged = true;
        addEventListener('message', ({ data }) => {
            const isOwn = data.api === (data.response ? 'toWidget' : 'fromWidget');
            if (isOwn) uxide.post(JSON.stringify(data));
        });
        addEventListener('uxide', ({ detail }) => postMessage(JSON.parse(detail), location.origin));
    }
";
const VIDEO: &str =
    "M4 7h10a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1Z M15 11l6-3v8l-6-3";

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Voice,
    Video,
}

/// Lets Element Call do what it asks for, except to read and write the messages of the room.
struct NoMessages;

impl CapabilitiesProvider for NoMessages {
    async fn acquire_capabilities(&self, mut wanted: Capabilities) -> Capabilities {
        let is_message = |filter: &Filter| {
            use MessageLikeEventFilter as Event;
            matches!(
                filter,
                Filter::MessageLike(
                    Event::RoomMessageWithMsgtype(_)
                        | Event::WithType(MessageLikeEventType::RoomMessage)
                )
            )
        };
        wanted.read.retain(|filter| !is_message(filter));
        wanted.send.retain(|filter| !is_message(filter));
        wanted
    }
}

/// What the app itself reads of the messages of Element Call.
#[derive(Deserialize)]
struct Said {
    action: String,
}

/// The buttons that start a call, and a line to join the one that runs.
#[component]
pub fn Calls(room: Room) -> impl IntoView {
    let running = signal(room.has_active_room_call());
    let allowed = signal(false);
    let direct = signal(false);
    let shown = stored(room.clone());
    spawn(async move {
        let mut changes = room.subscribe_info();
        loop {
            running.set(room.has_active_room_call());
            allowed.set(room.power_levels().await.is_ok_and(|levels| {
                levels.user_can_send_state(room.own_user_id(), StateEventType::CallMember)
            }));
            direct.set(room.is_direct().await.unwrap_or_default());
            if changes.next().await.is_none() {
                return;
            }
        }
    });
    ux! {
        if allowed.get() {
            Start { room: shown.get(), kind: Kind::Video }
            if direct.get() {
                Start { room: shown.get(), kind: Kind::Voice }
            }
            if running.get() {
                Row {
                    padding: space::M,
                    gap: space::M,
                    align: Align::Center,
                    background: LIME,
                    on_click: move || open(shown.get(), Kind::Video),
                    Icon { path: VIDEO, size: 22, color: INK }
                    Text { grow: 1, font_size: size::BODY, color: INK, "A call is going on" }
                    Text { font_size: size::BODY, weight: Weight::Semibold, color: INK, "Join" }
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

thread_local! {
    static OPEN: RefCell<Option<OwnedRoomId>> = const { RefCell::new(None) };
}

/// Whether the user is in the call of this room.
pub fn is_open(room: &Room) -> bool {
    OPEN.with_borrow(|open| open.as_deref() == Some(room.room_id()))
}

pub fn open(room: Room, kind: Kind) {
    show(room, kind, false);
}

/// The user has said yes to a call that rang, so nothing asks them again.
pub fn answer(room: Room, kind: Kind) {
    show(room, kind, true);
}

fn show(room: Room, kind: Kind, answered: bool) {
    if is_open(&room) {
        return;
    }
    hide_keyboard();
    push(
        "Call",
        move || ux! { Call { room: room.clone(), kind: kind, answered: answered } },
    );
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

/// Leaving the screen leaves the call.
#[component]
fn Call(room: Room, kind: Kind, answered: bool) -> impl IntoView {
    keep_screen_on(true);
    OPEN.set(Some(room.room_id().to_owned()));
    uxide::on_cleanup(|| OPEN.set(None));
    let ready = signal(Load::<Fixed<(WidgetSettings, String)>>::Loading);
    let shown = stored(room.clone());
    spawn(async move {
        ready.set(match prepare(&room, kind, answered).await {
            Ok(call) => Load::Ready(Fixed(call)),
            Err(error) => Load::Failed(explain(&error)),
        });
    });
    ux! {
        View {
            grow: 1,
            background: Color::Background,
            match ready.get() {
                Load::Loading => { Waiting {} }
                Load::Failed(error) => {
                    Notice { icon: icons::ALERT, title: "The call did not start", text: error }
                }
                Load::Ready(Fixed((settings, address))) => {
                    ElementCall { room: shown.get(), settings: settings, address: address }
                }
            }
        }
    }
}

#[component]
fn ElementCall(room: Room, settings: WidgetSettings, address: String) -> impl IntoView {
    let page = web_page();
    let (driver, handle) = WidgetDriver::new(settings);
    let handle = Arc::new(handle);
    spawn(async move {
        let _ = driver.run(room, NoMessages).await;
    });
    spawn({
        let handle = handle.clone();
        async move {
            while let Some(message) = handle.recv().await {
                page.post(&message);
            }
        }
    });
    // The bridge must be there before the page says its first word, and Uxide cannot say when a
    // page begins, only when it is complete.
    let complete = signal(false);
    spawn(async move {
        while !complete.get_untracked() {
            page.run(BRIDGE);
            sleep(50).await;
        }
    });
    let hear = move |message: String| {
        let said = serde_json::from_str::<Said>(&message);
        if said.is_ok_and(|said| said.action == "io.element.close") {
            pop();
        } else {
            handle.send(message);
        }
    };
    ux! {
        WebView {
            grow: 1,
            page: page,
            media: true,
            source: address,
            on_load: move || {
                page.run(BRIDGE);
                complete.set(true);
            },
            on_message: hear,
        }
    }
}

/// The address of Element Call for this room, and what the driver has to know about it.
async fn prepare(
    room: &Room,
    kind: Kind,
    answered: bool,
) -> Result<(WidgetSettings, String), Error> {
    if answered {
        see_the_caller(room).await?;
    }
    let running = room.has_active_room_call();
    let direct = room.is_direct().await?;
    let intent = match (running, direct, kind) {
        (true, true, Kind::Voice) => Intent::JoinExistingDmVoice,
        (true, true, Kind::Video) => Intent::JoinExistingDm,
        (true, false, _) => Intent::JoinExisting,
        (false, true, Kind::Voice) => Intent::StartCallDmVoice,
        (false, true, Kind::Video) => Intent::StartCallDm,
        (false, false, _) => Intent::StartCall,
    };
    let encryption = if room.latest_encryption_state().await?.is_encrypted() {
        EncryptionSystem::PerParticipantKeys
    } else {
        EncryptionSystem::Unencrypted
    };
    let settings = WidgetSettings::new_virtual_element_call_widget(
        VirtualElementCallWidgetProperties {
            element_call_url: ELEMENT_CALL.into(),
            widget_id: TransactionId::new().to_string(),
            encryption,
            ..Default::default()
        },
        VirtualElementCallWidgetConfig {
            intent: Some(intent),
            skip_lobby: answered.then_some(true),
            ..Default::default()
        },
    )?;
    let app = ClientProperties::new(&app_info().id, None, Some("dark".into()));
    let address = settings.generate_webview_url(room, app).await?;
    Ok((settings, address.into()))
}
