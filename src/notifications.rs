//! News while the app is not looked at. As long as it runs, its sync hears of them; otherwise the
//! server of the user wakes it through a push gateway ([values] in uxide.toml), and `woken` looks at
//! what is new.

use std::{cell::RefCell, collections::VecDeque, sync::Arc};

use matrix_sdk::{
    Client, Room,
    deserialized_responses::{RawAnySyncOrStrippedTimelineEvent, TimelineEvent},
    ruma::{
        EventId, MilliSecondsSinceUnixEpoch, OwnedEventId, RoomId,
        api::client::push::{PusherIds, PusherInit, PusherKind},
        events::{
            AnySyncMessageLikeEvent, AnySyncTimelineEvent, TimelineEventType,
            rtc::notification::{CallIntent, NotificationType},
        },
        push::{HttpPusherData, PushFormat},
    },
};
use matrix_sdk_ui::{
    notification_client::{
        NotificationClient, NotificationEvent, NotificationItem, NotificationProcessSetup,
        NotificationStatus, RawNotificationEvent,
    },
    timeline::TimelineItemContent,
};
use serde_json::json;
use tokio::sync::mpsc;
use uxide::{
    notifications::{PushMessage, PushService, PushToken, Wake},
    prelude::*,
    ringing::Ringing,
};

use crate::{account::Account, call, classic, describe, error::Error, room, rooms, wake};

/// Empty as long as nobody runs a gateway for this app.
pub const GATEWAY: &str = app_value!("push_gateway");

/// Asks the user, once there is an account that could have news.
pub fn ask() {
    Permission::Notifications.ask(|_| {});
}

/// The token of this phone, once the user allows notifications: now, or later in the settings. Without
/// one the app still shows what it hears of itself.
pub async fn token() -> Option<PushToken> {
    Notifications::register().await.ok()
}

/// Whether there is a gateway and the user wants to hear of news. Reactive.
pub fn are_wanted() -> bool {
    !GATEWAY.is_empty() && Permission::Notifications.access() == Access::Granted
}

/// What the user gets to know of an event.
pub enum News {
    Text(String),
    /// Somebody calls and waits for an answer.
    Call {
        who: String,
        is_video: bool,
        seconds: u32,
    },
}

impl News {
    /// Looks at an event, also in a room that this phone has not seen yet, and gives it with the name
    /// of the room. `None` if the user should not hear of it after all.
    pub async fn of(
        client: &Client,
        room: &RoomId,
        id: &EventId,
        setup: NotificationProcessSetup,
    ) -> Result<Option<(String, Self)>, Error> {
        let client = NotificationClient::new(client.clone(), setup).await?;
        let NotificationStatus::Event(item) = client.get_notification(room, id).await? else {
            return Ok(None);
        };
        let known = client.get_room(room);
        let news = Self::in_item(&item, known.as_ref()).await;
        Ok(news.map(|news| (item.room_computed_display_name, news)))
    }

    async fn in_item(item: &NotificationItem, room: Option<&Room>) -> Option<Self> {
        if let NotificationEvent::Invite(_) = &item.event {
            let who = item.sender_display_name.as_deref();
            return Some(Self::Text(describe::invitation(who)));
        }
        let (NotificationEvent::Timeline(event), RawNotificationEvent::Timeline(raw)) =
            (&item.event, &item.raw_event)
        else {
            return None;
        };
        let who = item.sender_display_name.as_deref();
        let who = who.unwrap_or(event.sender().localpart());
        if let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RtcNotification(call)) =
            &**event
        {
            let call = call.as_original()?;
            if call.content.notification_type != NotificationType::Ring {
                return Some(Self::Text(format!("{who} started a call")));
            }
            let until = call.content.expiration_ts(call.origin_server_ts, None);
            let now = MilliSecondsSinceUnixEpoch::now();
            let left = u64::from(until.get()).saturating_sub(u64::from(now.get())) / 1000;
            return Some(if left == 0 {
                Self::Text(format!("{who} called"))
            } else {
                Self::Call {
                    who: who.to_owned(),
                    is_video: call.content.call_intent != Some(CallIntent::Audio),
                    seconds: left.min(120) as u32,
                }
            });
        }
        if let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::CallInvite(call)) =
            &**event
        {
            let call = call.as_original()?;
            let seconds =
                classic::seconds_left(call).filter(|_| room.is_some_and(classic::is_for_two));
            return Some(match seconds {
                None => Self::Text(format!("{who} called")),
                Some(seconds) => Self::Call {
                    who: who.to_owned(),
                    is_video: classic::is_video(&call.content),
                    seconds,
                },
            });
        }
        if event.event_type() == TimelineEventType::RoomEncrypted {
            // Its key has not come in time.
            return Some(Self::Text("New message".into()));
        }
        let event = TimelineEvent::from_plaintext(raw.clone());
        let content = TimelineItemContent::from_event(room?, event).await?;
        let name_sender = !item.is_direct_message_room;
        Some(Self::Text(describe::news(who, &content, name_sender)))
    }

    async fn of_invitation(room: &Room) -> Option<(String, Self)> {
        let inviter = room.invite_details().await.ok()?.inviter;
        let who = inviter.as_ref().map(|who| who.name());
        Some((rooms::name(room), Self::Text(describe::invitation(who))))
    }
}

/// The events that the user knows of already: the sync and a push message bring the same ones.
fn is_known(id: &EventId) -> bool {
    thread_local! {
        static KNOWN: RefCell<VecDeque<OwnedEventId>> = RefCell::default();
    }
    KNOWN.with_borrow_mut(|known| {
        if known.iter().any(|other| other == id) {
            return true;
        }
        known.push_back(id.to_owned());
        if known.len() > 100 {
            known.pop_front();
        }
        false
    })
}

/// What a push message turns into, whether the app runs or not.
pub async fn woken(message: PushMessage) -> Wake {
    match look(&message).await {
        Ok(wake) => wake,
        // Better "New message" than nothing.
        Err(_) => Wake::AsSent,
    }
}

async fn look(message: &PushMessage) -> Result<Wake, Error> {
    let sent = |name: &str| message.data.get(name).ok_or("The message says too little.");
    let room_id = RoomId::parse(sent("room_id")?)?;
    let event = EventId::parse(sent("event_id")?)?;
    let folder = sent("account")?;
    let (client, setup) = wake::client(folder).await?;
    let user = client.user_id().ok_or("Signed out.")?;
    let found = News::of(&client, &room_id, &event, setup).await?;
    if is_known(&event) {
        return Ok(Wake::Quiet);
    }
    Ok(match found {
        None => Wake::Quiet,
        Some((title, News::Text(text))) => Wake::Show {
            id: room_id.to_string(),
            title,
            text,
            link: Some(room::page(user, &room_id).address().to_string()),
        },
        Some((_, call @ News::Call { .. })) => {
            let ring = wake::ring(&client, folder, &room_id, &event, call).ok_or("No call.")?;
            if cfg!(target_os = "ios") && wake::ring_by_apple(ring.clone()).await.is_err() {
                // It cannot ring, so at least it says who calls.
                return Ok(Wake::Show {
                    id: room_id.to_string(),
                    title: ring.name,
                    text: ring.text,
                    link: Some(ring.link),
                });
            }
            Wake::Ring(ring)
        }
    })
}

/// Shows what the push rules of the user let through, for as long as the client lives.
pub async fn show_news(account: Account) {
    let Account {
        client,
        user_id,
        sync,
        store,
        ..
    } = account;
    let folder = store.folder;
    // The first answer brings what was there before.
    client.wait_for_sync().await;
    let since = MilliSecondsSinceUnixEpoch::now();
    let (sender, mut news) = mpsc::unbounded_channel::<(Room, Option<OwnedEventId>)>();
    client
        .register_notification_handler(move |notification, room, _| {
            let news = match notification.event {
                RawAnySyncOrStrippedTimelineEvent::Sync(event) => {
                    let event = TimelineEvent::from_plaintext(event);
                    let is_new = event.timestamp().is_some_and(|sent| sent >= since);
                    is_new
                        .then(|| event.event_id().map(|id| Some(id.to_owned())))
                        .flatten()
                }
                RawAnySyncOrStrippedTimelineEvent::Stripped(_) => Some(None),
            };
            if let Some(news) = news {
                // Nobody listens any more after signing out.
                let _ = sender.send((room, news));
            }
            async {}
        })
        .await;
    drop(client);
    let sync = {
        let weak = Arc::downgrade(&sync);
        drop(sync);
        weak
    };
    while let Some((room, event)) = news.recv().await {
        let page = room::page(&user_id, room.room_id()).address().to_string();
        let is_open = || app_active() && uxide::address() == page;
        let Some(sync_service) = sync.upgrade() else {
            return;
        };
        let news = match &event {
            Some(id) => {
                let setup = NotificationProcessSetup::SingleProcess { sync_service };
                let found = News::of(&room.client(), room.room_id(), id, setup).await;
                found.unwrap_or_else(|_| {
                    Some((rooms::name(&room), News::Text("New message".into())))
                })
            }
            None => News::of_invitation(&room).await,
        };
        if event.as_deref().is_some_and(is_known) {
            continue;
        }
        match (news, &event) {
            (Some((title, News::Text(text))), _) if !is_open() => {
                let id = room.room_id().to_string();
                Notifications::show(id, title, text, 0, Some(page.clone())).run();
            }
            (Some((_, call @ News::Call { .. })), Some(event)) if !call::is_open(&room) => {
                let (client, room) = (room.client(), room.room_id());
                if let Some(ring) = wake::ring(&client, &folder, room, event, call) {
                    Ringing::ring(ring).run();
                }
            }
            _ => {}
        }
    }
}

/// The user looks at the room, so its news are old.
pub fn seen(room: &Room) {
    Notifications::cancel(room.room_id().to_string()).run();
}

/// What the gateway puts into every message, in the shape that the service wants.
/// It names the account by its folder, a word by chance that says nothing about the user.
fn words(service: PushService, folder: &str) -> serde_json::Value {
    let (title, body) = ("Snug", "New message");
    match service {
        // Firebase refuses a message in which anything here is not a text.
        PushService::Firebase => json!({ "title": title, "body": body, "account": folder }),
        _ => json!({
            "aps": {
                "alert": { "title": title, "body": body },
                "sound": "default",
                // Lets the app look at it before it is shown.
                "mutable-content": 1,
            },
            "account": folder,
        }),
    }
}

/// Tells the server of an account where to send news while the app is closed. The gateway gets the
/// ID of a message only, never what it says: `woken` looks for that.
pub async fn send_to(account: &Account, token: PushToken) -> Result<(), Error> {
    let app = app_info();
    let platform = match token.service {
        PushService::Firebase => "android",
        PushService::AppleSandbox => "ios.sandbox",
        PushService::Apple | PushService::Web => "ios",
    };
    let mut data = HttpPusherData::new(GATEWAY.to_owned());
    data.format = Some(PushFormat::EventIdOnly);
    data.data.insert(
        "default_payload".into(),
        words(token.service, &account.store.folder),
    );
    let pusher = PusherInit {
        ids: PusherIds::new(token.token, format!("{}.{platform}", app.id)),
        kind: PusherKind::Http(data),
        app_display_name: app.name,
        device_display_name: "Snug".into(),
        profile_tag: None,
        lang: language(),
    };
    // Several accounts share the token of one phone.
    Ok(account.client.pusher().set(pusher.into(), true).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_service_gets_words_that_it_takes() {
        let firebase = words(PushService::Firebase, "a");
        let all = firebase.as_object().unwrap();
        assert!(!all.is_empty() && all.values().all(serde_json::Value::is_string));
        let apple = words(PushService::Apple, "a");
        assert_eq!(apple["aps"]["alert"]["body"], "New message");
    }
}
