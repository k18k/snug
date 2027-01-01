//! Snug without a screen: a push message or the answer to a call has started it.

use std::cell::Cell;

use matrix_sdk::{
    Client,
    ruma::{
        EventId, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId,
        api::client::state::get_state_events,
        events::{AnyStateEvent, StateEventType},
        serde::Raw,
    },
};
use matrix_sdk_ui::notification_client::NotificationProcessSetup;
use serde_json::json;
use uxide::{
    notifications::{PushService, PushToken},
    prelude::*,
    ringing::{Ring, RingEvent, Ringing},
};

use crate::{
    Page,
    account::Saved,
    accounts::{Accounts, KEY},
    call, classic,
    error::Error,
    notifications::{GATEWAY, News},
};

/// How long a phone rings at most, in seconds.
const LONGEST: u32 = 120;
const CALL_TOKEN: &str = "call token";

thread_local! {
    static RUNNING: Cell<Option<Accounts>> = const { Cell::new(None) };
}

/// The app has a screen now, and its accounts are the ones to ask.
pub fn app_runs(accounts: Accounts) {
    RUNNING.set(Some(accounts));
}

/// The client of an account, by its folder: that of the app if it runs, or one of its own.
pub async fn client(folder: &str) -> Result<(Client, NotificationProcessSetup), Error> {
    if let Some(accounts) = RUNNING.get() {
        while matches!(accounts.get(), Load::Loading) {
            sleep(50).await;
        }
        let account = accounts
            .list()
            .into_iter()
            .find(|account| account.store.folder == folder);
        let account = account.ok_or("Signed out.")?;
        let sync_service = account.sync;
        let setup = NotificationProcessSetup::SingleProcess { sync_service };
        return Ok((account.client, setup));
    }
    let saved = Secrets::get(KEY).await.ok_or("Nobody is signed in.")?;
    let saved: Vec<Saved> = serde_json::from_str(&saved)?;
    let saved = saved.into_iter().find(|saved| saved.store.folder == folder);
    let (client, store) = saved.ok_or("Signed out.")?.open("wake").await?;
    let mut changes = client.subscribe_to_session_changes();
    let of = client.clone();
    spawn(async move {
        while changes.recv().await.is_ok() {
            keep(&of, &store).await;
        }
    });
    Ok((client, NotificationProcessSetup::MultipleProcesses))
}

/// The server gives out every token once: the app needs the new ones.
async fn keep(client: &Client, store: &crate::account::Store) {
    let saved = Secrets::get(KEY).await.unwrap_or_default();
    let Ok(mut all) = serde_json::from_str::<Vec<Saved>>(&saved) else {
        return;
    };
    for one in &mut all {
        if one.store == *store
            && let Some(new) = Saved::of(client, store)
        {
            *one = new;
        }
    }
    if let Ok(all) = serde_json::to_string(&all) {
        Secrets::set(KEY, all).await;
    }
}

/// The call for the phone to ring with.
pub fn ring(
    client: &Client,
    folder: &str,
    room: &RoomId,
    event: &EventId,
    call: News,
) -> Option<Ring> {
    let News::Call {
        who,
        is_video,
        seconds,
    } = call
    else {
        return None;
    };
    let page = Page::Call {
        user: client.user_id()?.to_string(),
        room: room.to_string(),
        kind: if is_video { "video" } else { "voice" }.into(),
    };
    // All that is needed to decline it.
    let id = format!("{folder} {room} {event}");
    Some(Ring {
        id,
        name: who,
        text: format!("Snug {} call", if is_video { "video" } else { "voice" }),
        is_video,
        own_sound: true,
        link: page.address().to_string(),
        seconds: seconds.min(LONGEST),
    })
}

/// Keeps the token with which Apple starts the app for a call: `ring_by_apple` runs without the app.
pub fn keep_token() {
    Ringing::on_token(|token| {
        spawn(async move {
            if let Ok(token) = serde_json::to_string(&token) {
                Secrets::set(CALL_TOKEN, token).await;
            }
        });
    });
}

/// On iOS a usual message cannot make the phone ring, only one of the kind for calls. This phone has just
/// read that somebody calls, so it asks the gateway for one to itself. Nobody else learns who calls.
pub async fn ring_by_apple(ring: Ring) -> Result<(), Error> {
    let token = Secrets::get(CALL_TOKEN).await.ok_or("No token.")?;
    let token: PushToken = serde_json::from_str(&token)?;
    let kind = match token.service {
        PushService::AppleSandbox => "voip.sandbox",
        _ => "voip",
    };
    // It has to be there before the message comes.
    Ringing::ring(ring).await;
    let body = json!({ "notification": {
        "event_id": "$call",
        "room_id": "!call",
        "prio": "high",
        "counts": {},
        "devices": [{ "app_id": format!("{}.ios.{kind}", app_info().id), "pushkey": token.token }],
    }});
    let gateway = matrix_sdk::reqwest::Client::new().post(GATEWAY);
    gateway
        .body(body.to_string())
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

/// Stops the ringing when nobody waits any more, or when the user is in the call on another device.
/// Nothing may sync here, so it asks the server.
async fn watch(id: &str) -> Result<(), Error> {
    let (folder, room, event) = parts(id)?;
    let (client, _) = client(folder).await?;
    if let Some(room) = client.get_room(&room)
        && classic::is_invitation(&room, &event).await
    {
        for _ in 0..LONGEST / 3 {
            sleep(3000).await;
            if call::is_rung(id) {
                break;
            }
            let waits = classic::waiting(&room).await;
            if waits.is_ok_and(|call| call.is_none_or(|call| call.event != event)) {
                Ringing::stop(id.to_owned()).run();
                break;
            }
        }
        return Ok(());
    }
    for _ in 0..LONGEST / 3 {
        sleep(3000).await;
        let request = get_state_events::v3::Request::new(room.clone());
        let Ok(state) = client.send(request).await else {
            continue;
        };
        if call::is_rung(id) {
            break;
        }
        let in_call: Vec<OwnedUserId> = state.room_state.iter().filter_map(in_a_call).collect();
        if in_call.is_empty() || in_call.iter().any(|who| Some(&**who) == client.user_id()) {
            Ringing::stop(id.to_owned()).run();
            break;
        }
    }
    Ok(())
}

/// Who it is, if this says that somebody is in a call. Whoever has left has an empty one.
fn in_a_call(event: &Raw<AnyStateEvent>) -> Option<OwnedUserId> {
    let kind = event.get_field::<StateEventType>("type").ok()??;
    let content = event
        .get_field::<serde_json::Map<String, serde_json::Value>>("content")
        .ok()??;
    let is_in = kind == StateEventType::CallMember && !content.is_empty();
    is_in.then(|| event.get_field("sender").ok()?).flatten()
}

/// What happens to a call that rings. An answered one opens by its address.
pub async fn called(id: String, event: RingEvent) {
    // Nobody hears of what goes wrong: the phone may be locked.
    let _ = match event {
        RingEvent::Rings => watch(&id).await,
        RingEvent::Declined => decline(&id).await,
        RingEvent::Answered => {
            call::rung(&id).await;
            Ok(())
        }
        RingEvent::Ended => {
            call::hang_up(&id);
            Ok(())
        }
        RingEvent::Muted(on) => {
            call::mute(&id, on);
            Ok(())
        }
    };
}

/// The account, the room and the event that the id of a call is made of.
fn parts(id: &str) -> Result<(&str, OwnedRoomId, OwnedEventId), Error> {
    let mut parts = id.split(' ');
    let mut part = || parts.next().ok_or("Not a call of this app.");
    Ok((part()?, RoomId::parse(part()?)?, EventId::parse(part()?)?))
}

async fn decline(id: &str) -> Result<(), Error> {
    let (folder, room, event) = parts(id)?;
    let (client, _) = client(folder).await?;
    let room = client.get_room(&room).ok_or("No such room.")?;
    if classic::is_invitation(&room, &event).await {
        return match classic::waiting(&room).await? {
            Some(call) if call.event == event => classic::decline(&room, call).await,
            _ => Ok(()),
        };
    }
    let words = room.make_decline_call_event(&event).await?;
    room.send(words).await?;
    Ok(())
}
