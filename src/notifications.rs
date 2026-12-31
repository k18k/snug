//! News while the app is not looked at. As long as it runs, it shows them itself; the server of the
//! user wakes it through a push gateway, once there is one ([values] in uxide.toml).

use std::sync::Arc;

use matrix_sdk::{
    Room,
    deserialized_responses::{RawAnySyncOrStrippedTimelineEvent, TimelineEvent},
    ruma::{
        MilliSecondsSinceUnixEpoch, OwnedEventId,
        api::client::push::{PusherIds, PusherInit, PusherKind},
        events::TimelineEventType,
        push::{HttpPusherData, PushFormat},
    },
};
use matrix_sdk_ui::{
    notification_client::{
        NotificationClient, NotificationEvent, NotificationProcessSetup, NotificationStatus,
        RawNotificationEvent,
    },
    sync_service::SyncService,
    timeline::TimelineItemContent,
};
use tokio::sync::mpsc;
use uxide::{
    notifications::{PushService, PushToken},
    prelude::*,
};

use crate::{account::Account, describe, error::Error, room, rooms};

/// Empty as long as nobody runs a gateway for this app.
const GATEWAY: &str = app_value!("push_gateway");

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

enum News {
    Event(OwnedEventId),
    Invitation,
}

impl News {
    /// What it says, or `None` if the user should not hear of it after all.
    async fn text(self, room: &Room, sync: Arc<SyncService>) -> Option<String> {
        let Self::Event(id) = self else {
            let inviter = room.invite_details().await.ok()?.inviter;
            return Some(describe::invitation(inviter.as_ref().map(|who| who.name())));
        };
        // A message can come before its key. The SDK waits for it here, and then asks the push
        // rules again, as they may be about the words.
        let setup = NotificationProcessSetup::SingleProcess { sync_service: sync };
        let status = async {
            let client = NotificationClient::new(room.client(), setup).await?;
            client
                .get_notification_with_context(room.room_id(), &id)
                .await
        };
        let said = match status.await {
            Ok(NotificationStatus::Event(item)) => {
                let NotificationEvent::Timeline(event) = &item.event else {
                    return None;
                };
                let RawNotificationEvent::Timeline(raw) = &item.raw_event else {
                    return None;
                };
                if event.event_type() == TimelineEventType::RoomEncrypted {
                    None
                } else {
                    let who = item.sender_display_name.as_deref();
                    let who = who.unwrap_or(event.sender().localpart());
                    let event = TimelineEvent::from_plaintext(raw.clone());
                    let content = TimelineItemContent::from_event(room, event).await?;
                    Some(describe::news(who, &content, !item.is_direct_message_room))
                }
            }
            Ok(_) => return None,
            Err(_) => None,
        };
        Some(said.unwrap_or_else(|| "New message".into()))
    }
}

/// Shows what the push rules of the user let through, for as long as the client lives.
pub async fn show_news(account: Account) {
    let Account {
        client,
        user_id,
        sync,
        ..
    } = account;
    // The first answer brings what was there before.
    client.wait_for_sync().await;
    let since = MilliSecondsSinceUnixEpoch::now();
    let (sender, mut news) = mpsc::unbounded_channel::<(Room, News)>();
    client
        .register_notification_handler(move |notification, room, _| {
            let news = match notification.event {
                RawAnySyncOrStrippedTimelineEvent::Sync(event) => {
                    let event = TimelineEvent::from_plaintext(event);
                    let is_new = event.timestamp().is_some_and(|sent| sent >= since);
                    is_new
                        .then(|| event.event_id().map(|id| News::Event(id.to_owned())))
                        .flatten()
                }
                RawAnySyncOrStrippedTimelineEvent::Stripped(_) => Some(News::Invitation),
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
    while let Some((room, news)) = news.recv().await {
        let page = room::page(&user_id, &room).address().to_string();
        let is_open = || app_active() && uxide::address() == page;
        let Some(sync) = sync.upgrade() else { return };
        if is_open() {
            continue;
        }
        if let Some(text) = news.text(&room, sync).await
            && !is_open()
        {
            Notifications::show(
                room.room_id().to_string(),
                rooms::name(&room),
                text,
                0,
                Some(page.clone()),
            )
            .run();
        }
    }
}

/// The user looks at the room, so its news are old.
pub fn seen(room: &Room) {
    Notifications::cancel(room.room_id().to_string()).run();
}

/// What the gateway puts into every message, in the shape that the service wants.
fn words(service: PushService) -> serde_json::Value {
    let (title, body) = ("Snug", "New message");
    match service {
        // Firebase refuses a message in which anything here is not a text.
        PushService::Firebase => serde_json::json!({ "title": title, "body": body }),
        _ => serde_json::json!({
            "aps": { "alert": { "title": title, "body": body }, "sound": "default" },
        }),
    }
}

/// Tells the server of an account where to send news while the app is closed. The gateway gets the
/// ID of a message only, never what it says, so the notification cannot say it either.
pub async fn send_to(account: &Account, token: PushToken) -> Result<(), Error> {
    let app = app_info();
    let platform = match token.service {
        PushService::Firebase => "android",
        PushService::AppleSandbox => "ios.sandbox",
        PushService::Apple | PushService::Web => "ios",
    };
    let mut data = HttpPusherData::new(GATEWAY.to_owned());
    data.format = Some(PushFormat::EventIdOnly);
    data.data
        .insert("default_payload".into(), words(token.service));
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
        let firebase = words(PushService::Firebase);
        let all = firebase.as_object().unwrap();
        assert!(!all.is_empty() && all.values().all(serde_json::Value::is_string));
        let apple = words(PushService::Apple);
        assert_eq!(apple["aps"]["alert"]["body"], "New message");
    }
}
