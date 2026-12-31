//! One room: the conversation, or the question whether to join.

use std::sync::Arc;

use futures_util::StreamExt;
use matrix_sdk::{
    Client, Room, RoomState,
    ruma::{
        OwnedEventId, OwnedRoomId, RoomId, UserId,
        api::client::receipt::create_receipt::v3::ReceiptType,
        events::{
            AnyMessageLikeEventContent, AnySyncTimelineEvent, StateEventType, TimelineEventType,
            room::message::MessageType,
        },
    },
};
use matrix_sdk_ui::eyeball_im::Vector;
use matrix_sdk_ui::timeline::{
    RoomExt, Timeline, TimelineEventFocusThreadMode, TimelineFocus, TimelineItem, TimelineItemKind,
    TimelineReadReceiptTracking, VirtualTimelineItem, default_event_filter,
};
use uxide::prelude::*;

use crate::{
    Page,
    account::Account,
    accounts::Accounts,
    action::run,
    call::{self, Calls, Kind},
    composer::{Composer, Draft},
    describe,
    details::Details,
    error::{Error, explain},
    media::Avatar,
    message::{Aside, Message},
    notifications, rooms,
    ui::{Fixed, MainButton, Notice, Waiting, size, space},
};

/// How many older messages come at a time.
const PAGE: u16 = 30;

/// An entry of the conversation. The SDK makes a new one for every change.
#[derive(Clone)]
pub struct Item(pub Arc<TimelineItem>);

impl PartialEq for Item {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Which messages of a room are on the screen.
#[derive(Clone, PartialEq)]
pub enum Focus {
    /// The newest, without what is said in threads.
    Live,
    Thread(OwnedEventId),
    /// One message and what was said around it.
    Event(OwnedEventId),
    Pinned,
    /// Only pictures, films, sounds and files.
    Files,
}

impl Focus {
    fn title(&self) -> &'static str {
        match self {
            Self::Live => "",
            Self::Thread(_) => "Thread",
            Self::Event(_) => "Message",
            Self::Pinned => "Pinned messages",
            Self::Files => "Files",
        }
    }
}

impl From<Focus> for TimelineFocus {
    fn from(focus: Focus) -> Self {
        match focus {
            Focus::Live => Self::Live {
                hide_threaded_events: true,
            },
            Focus::Files => Self::Live {
                hide_threaded_events: false,
            },
            Focus::Thread(thread_id) => Self::Thread { thread_id },
            Focus::Event(target) => Self::Event {
                target,
                num_context_events: PAGE,
                thread_mode: TimelineEventFocusThreadMode::Automatic {
                    hide_threaded_events: false,
                },
            },
            Focus::Pinned => Self::PinnedEvents,
        }
    }
}

/// What everything in a conversation needs.
#[derive(Clone)]
pub struct Chat {
    pub account: Account,
    pub timeline: Arc<Timeline>,
    pub focus: Focus,
    pub draft: Signal<Draft>,
    /// For `action::run`. A message is built again with every change, so it cannot have its own.
    pub busy: Signal<bool>,
    /// Whether the user may delete the messages of others, and pin.
    pub may_redact: bool,
    pub may_pin: bool,
}

impl PartialEq for Chat {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.timeline, &other.timeline)
    }
}

/// The address of a room, for notifications.
pub fn page(user: &UserId, room: &RoomId) -> Page {
    Page::Room {
        user: user.to_string(),
        room: room.to_string(),
    }
}

/// The chat with a person: the one that is there, or a new one.
pub async fn direct(client: &Client, user: &UserId) -> Result<Room, Error> {
    Ok(match client.get_dm_room(user) {
        Some(room) => room,
        None => client.create_dm(user).await?,
    })
}

pub fn open(account: &Account, room: &Room) {
    go(page(&account.user_id, room.room_id()));
}

/// Another view of a room, on top of the conversation.
pub fn show(account: &Account, room: &Room, focus: Focus) {
    let (account, room) = (account.clone(), room.clone());
    push(focus.title(), move || {
        ux! {
            Conversation { account: account.clone(), room: room.clone(), focus: focus.clone() }
        }
    });
}

/// Shows the room of an address, in the account that it belongs to.
pub fn arrive(accounts: Accounts, user: &str, room: &str, kind: Option<Kind>) {
    let list = accounts.list();
    let account = list.iter().find(|account| account.user_id == user);
    let room_id = OwnedRoomId::try_from(room);
    let found = account
        .zip(room_id.ok())
        .and_then(|(account, id)| Some((account.clone(), account.client.get_room(&id)?)));
    match found {
        Some((account, room)) if list.first() == Some(&account) => {
            let shown = room.clone();
            push(
                rooms::name(&room),
                move || ux! { RoomScreen { account: account.clone(), room: shown.clone() } },
            );
            if let Some(kind) = kind {
                call::answer(room, kind);
            }
        }
        Some((account, room)) => spawn(async move {
            accounts.show(&account).await;
            open(&account, &room);
            if let Some(kind) = kind {
                call::answer(room, kind);
            }
        }),
        // A tap on a notification has started the app: the accounts are not open yet, or have not heard
        // of a new room.
        None => {
            let (user, room) = (user.to_owned(), room.to_owned());
            spawn(async move {
                if is_there_soon(accounts, &user, &room).await {
                    arrive(accounts, &user, &room, kind);
                }
            });
        }
    }
}

async fn is_there_soon(accounts: Accounts, user: &str, room: &str) -> bool {
    let Ok(id) = OwnedRoomId::try_from(room) else {
        return false;
    };
    for _ in 0..200 {
        let list = accounts.list();
        let account = list.iter().find(|account| account.user_id == user);
        if account.is_some_and(|account| account.client.get_room(&id).is_some()) {
            return true;
        }
        sleep(50).await;
    }
    false
}

#[component]
fn RoomScreen(account: Account, room: Room) -> impl IntoView {
    let title = signal(rooms::name(&room));
    let invited = signal(room.state() == RoomState::Invited);
    set_title(move || title.get());
    let mut changes = room.subscribe_info();
    let (watched, room) = (room.clone(), stored(room));
    spawn(async move {
        while changes.next().await.is_some() {
            title.set(rooms::name(&watched));
            invited.set(watched.state() == RoomState::Invited);
        }
    });
    let account = stored(account);
    ux! {
        if invited.get() {
            Invitation { room: room.get() }
        } else {
            About { account: account.get(), room: room.get() }
            Calls { room: room.get() }
            Moved { account: account.get(), room: room.get() }
            Conversation { account: account.get(), room: room.get(), focus: Focus::Live }
        }
    }
}

#[component]
fn Invitation(room: Room) -> impl IntoView {
    let busy = signal(false);
    let who = signal(String::new());
    let name = signal(rooms::name(&room));
    let picture = signal(room.avatar_url());
    let client = room.client();
    let room = stored(room);
    spawn(async move {
        if let Ok(invite) = room.get().invite_details().await {
            let inviter = invite.inviter.map_or_else(
                || invite.inviter_id.to_string(),
                |member| member.name().to_owned(),
            );
            who.set(format!("{inviter} invites you"));
        }
    });
    let decide = move |join: bool| {
        run(busy, "That did not work", async move {
            let room = room.get();
            if !join {
                room.leave().await?;
                pop();
                return Ok(());
            }
            let invite = room.invite_details().await?;
            let direct = room.is_direct().await?;
            // The screen follows the room.
            room.join().await?;
            // The SDK forgets this when the sync is faster than the answer to joining, and then
            // the next message to this person would start a second chat.
            if direct && !room.is_direct().await? {
                let me = room.client().account();
                me.mark_as_dm(room.room_id(), &[invite.inviter_id]).await?;
            }
            Ok(())
        })
    };
    ux! {
        View {
            grow: 1,
            background: Color::Background,
            padding: space::L,
            gap: space::M,
            justify: Justify::Center,
            View {
                align: Align::Center,
                gap: space::S,
                Avatar { client: client, name: name, picture: picture, size: 72 }
                Text {
                    font_size: size::HEADING,
                    weight: Weight::Semibold,
                    align: Align::Center,
                    "{name}"
                }
                Text {
                    font_size: size::BODY,
                    color: Color::SecondaryText,
                    align: Align::Center,
                    "{who}"
                }
            }
            MainButton { text: "Join", busy: busy, on_click: move || decide(true) }
            Button { disabled: move || busy.get(), on_click: move || decide(false), "Decline" }
        }
    }
}

#[component]
fn About(account: Account, room: Room) -> impl IntoView {
    let about = stored((account, room));
    header_action(icons::INFO, "About this room", move || {
        hide_keyboard();
        push("About this room", move || {
            let (account, room) = about.get();
            ux! { Details { account: account, room: room } }
        })
    });
    ux! {}
}

/// A room that was upgraded goes on in another one.
#[component]
fn Moved(account: Account, room: Room) -> impl IntoView {
    let next = room.successor_room().map(|next| next.room_id);
    let busy = signal(false);
    let account = stored(account);
    let go_on = move |id: OwnedRoomId| {
        run(busy, "That did not work", async move {
            let account = account.get();
            let room = match account.client.get_room(&id) {
                Some(room) if room.state() == RoomState::Joined => room,
                _ => account.client.join_room_by_id(&id).await?,
            };
            pop_to_root();
            open(&account, &room);
            Ok(())
        });
    };
    ux! {
        if let Some(id) = next.clone() {
            View {
                padding: space::M,
                MainButton {
                    text: "This room has moved. Go to the new one",
                    busy: busy,
                    on_click: move || go_on(id.clone()),
                }
            }
        }
    }
}

#[component]
fn Conversation(account: Account, room: Room, focus: Focus) -> impl IntoView {
    let chat = signal(Load::<Chat>::Loading);
    let items = signal(Vector::<Item>::new());
    let draft = signal(Draft::default());
    let busy = signal(false);
    spawn(async move {
        if let Err(error) = follow(account, room, focus, chat, items, (draft, busy)).await {
            chat.set(Load::Failed(explain(&error)));
        }
    });
    ux! {
        View {
            grow: 1,
            background: Color::Background,
            match chat.get() {
                Load::Loading => { Waiting {} }
                Load::Failed(error) => {
                    Notice { icon: icons::ALERT, title: "The messages did not load", text: error }
                }
                Load::Ready(chat) => { Messages { chat: chat, items: items } }
            }
        }
    }
}

/// Whether people want to read about it. A new room begins with several of the others.
fn is_news(event: TimelineEventType) -> bool {
    use TimelineEventType as Type;
    !matches!(
        event,
        Type::RoomPowerLevels
            | Type::RoomJoinRules
            | Type::RoomHistoryVisibility
            | Type::RoomGuestAccess
            | Type::RoomCanonicalAlias
            // Somebody has joined or left a call. That it began is a message of its own.
            | Type::CallMember
    )
}

fn is_file(event: &AnySyncTimelineEvent) -> bool {
    let AnySyncTimelineEvent::MessageLike(event) = event else {
        return false;
    };
    let Some(AnyMessageLikeEventContent::RoomMessage(message)) = event.original_content() else {
        return false;
    };
    matches!(
        message.msgtype,
        MessageType::Image(_)
            | MessageType::Video(_)
            | MessageType::Audio(_)
            | MessageType::File(_)
    )
}

/// Builds the timeline and keeps the items as it says.
async fn follow(
    account: Account,
    room: Room,
    focus: Focus,
    chat: Signal<Load<Chat>>,
    items: Signal<Vector<Item>>,
    (draft, busy): (Signal<Draft>, Signal<bool>),
) -> Result<(), Error> {
    // Sliding sync sends more of the rooms that are open.
    account
        .sync
        .room_list_service()
        .set_room_subscriptions(&[room.room_id()])
        .await;
    let timeline = room
        .timeline_builder()
        .with_focus(focus.clone().into())
        .track_read_marker_and_receipts(TimelineReadReceiptTracking::MessageLikeEvents)
        .event_filter({
            let files = focus == Focus::Files;
            move |event, rules| {
                default_event_filter(event, rules)
                    && if files {
                        is_file(event)
                    } else {
                        is_news(event.event_type())
                    }
            }
        })
        .build()
        .await?;
    let timeline = Arc::new(timeline);
    let (first, mut changes) = timeline.subscribe().await;
    items.update(|items| *items = first.into_iter().map(Item).collect());
    let me = room.own_user_id();
    let rights = room.power_levels_or_default().await;
    chat.set(Load::Ready(Chat {
        account,
        timeline: timeline.clone(),
        focus,
        draft,
        busy,
        may_redact: rights.user_can_redact_event_of_other(me),
        may_pin: rights.user_can_send_state(me, StateEventType::RoomPinnedEvents),
    }));
    spawn({
        let timeline = timeline.clone();
        async move { timeline.fetch_members().await }
    });
    while let Some(changes) = changes.next().await {
        items.update(|items| {
            for change in changes {
                change.map(Item).apply(items);
            }
        });
    }
    Ok(())
}

#[component]
fn Messages(chat: Chat, items: Signal<Vector<Item>>) -> impl IntoView {
    let loading = signal(false);
    let timeline = stored(chat.timeline.clone());
    let begins = memo(move || {
        items.with(|items| {
            items
                .front()
                .is_some_and(|first| first.0.is_timeline_start())
        })
    });
    let older = move || {
        if loading.get_untracked() || begins.get_untracked() {
            return;
        }
        loading.set(true);
        spawn(async move {
            // Without a connection the next look at the first message tries again.
            let _ = timeline.get().paginate_backwards(PAGE).await;
            loading.set(false);
        });
    };
    older();

    // Whoever sees the newest message has read it.
    let writes_here = matches!(chat.focus, Focus::Live | Focus::Thread(_));
    let newest = memo(move || items.with(|items| items.back().cloned()));
    effect(move || {
        if writes_here && app_active() && newest.get().is_some() {
            notifications::seen(timeline.get().room());
            spawn(async move {
                // It is sent again with the next message.
                let _ = timeline.get().mark_as_read(ReceiptType::Read).await;
            });
        }
    });

    let typing = signal(String::new());
    spawn({
        let room = chat.timeline.room().clone();
        async move {
            let (_guard, mut changes) = room.subscribe_to_typing_notifications();
            while let Ok(users) = changes.recv().await {
                let mut names = Vec::new();
                for user in users {
                    let member = room.get_member_no_sync(&user).await.ok().flatten();
                    names.push(member.map_or_else(
                        || user.localpart().to_owned(),
                        |member| member.name().to_owned(),
                    ));
                }
                typing.set(match names.as_slice() {
                    [] => String::new(),
                    [one] => format!("{one} is typing"),
                    [one, two] => format!("{one} and {two} are typing"),
                    _ => "Several people are typing".into(),
                });
            }
        }
    });

    let row_chat = stored(chat.clone());
    ux! {
        if loading.get() {
            View {
                padding: space::S,
                align: Align::Center,
                Spinner { label: "Loading older messages" }
            }
        }
        List {
            grow: 1,
            stick_to_end: true,
            separators: false,
            row_padding: 0,
            count: move || items.with(Vector::len),
            row: move |index: Signal<usize>| {
                effect(move || {
                    if index.get() == 0 {
                        older()
                    }
                });
                // One signal for both: with two, the row could be built again with a new
                // neighbour and the old message, and keep it.
                let shown = memo(move || {
                    items.with(|items| {
                        let index = index.get();
                        let sender = |index: usize| {
                            let event = items.get(index)?.0.as_event()?;
                            event.content().as_msglike().map(|_| event.sender())
                        };
                        // The first of several messages of a person says who it is.
                        let begins_group = index == 0 || sender(index) != sender(index - 1);
                        items.get(index).map(|item| (item.clone(), begins_group))
                    })
                });
                ux! {
                    if let Some((item, begins_group)) = shown.get() {
                        Entry { chat: row_chat.get(), item: item, begins_group: begins_group }
                    }
                }
            },
        }
        if !typing.with(String::is_empty) {
            View {
                padding_x: space::M,
                padding_top: space::XS,
                Text { font_size: size::SMALL, color: Color::SecondaryText, "{typing}" }
            }
        }
        if writes_here { Composer { chat: chat.clone() } }
    }
}

/// One entry of the timeline: a message, or a line about anything else.
#[component]
fn Entry(chat: Chat, item: Item, begins_group: bool) -> impl IntoView {
    let item = stored(item.0);
    let message = move || {
        item.with(|item| {
            item.as_event()
                .filter(|event| event.content().as_msglike().is_some())
                .cloned()
                .map(Fixed)
        })
    };
    ux! {
        if let Some(event) = message() {
            Message { chat: chat.clone(), event: event.0, begins_group: begins_group }
        } else {
            Aside { text: item.with(|item| aside(item.kind())) }
        }
    }
}

fn aside(item: &TimelineItemKind) -> String {
    match item {
        TimelineItemKind::Event(event) => describe::content(
            &describe::sender(event.sender(), event.sender_profile()),
            event.content(),
        ),
        TimelineItemKind::Virtual(VirtualTimelineItem::DateDivider(day)) => {
            let day = Date::at(describe::milliseconds(*day));
            if day == Date::today() {
                "Today".into()
            } else {
                format::date_as(day, DateStyle::Long)
            }
        }
        TimelineItemKind::Virtual(VirtualTimelineItem::ReadMarker) => "New messages".into(),
        TimelineItemKind::Virtual(VirtualTimelineItem::TimelineStart) => {
            "This is where the room begins".into()
        }
    }
}
