//! The list of rooms, the first screen of an account.

use std::{
    pin::{Pin, pin},
    rc::Rc,
};

use futures_util::{
    StreamExt,
    future::{join_all, select},
    pin_mut,
};
use matrix_sdk::{
    Room, RoomState,
    ruma::{OwnedMxcUri, OwnedRoomId, api::client::receipt::create_receipt::v3::ReceiptType},
};
use matrix_sdk_ui::{
    eyeball_im::Vector,
    room_list_service::{RoomListItem, RoomListLoadingState, filters::*},
    spaces::SpaceService,
    sync_service::State,
    timeline::{LatestEventValue, LatestEventValueLocalState, RoomExt},
};
use uxide::prelude::*;

use crate::{
    account::Account,
    action::run,
    describe,
    error::{Error, explain},
    media::Avatar,
    new_chat::NewChat,
    profile::Profiles,
    room,
    rows::Rows,
    security::SafetyBanner,
    spaces,
    ui::{INK, LIME, Notice, SearchField, Waiting, size, space},
    verification::{self, Verify},
};

/// How many rooms the list gets at a time while the user scrolls.
const PAGE: usize = 50;
const PICTURE: f64 = 48.0;

/// Which rooms the list shows.
#[derive(Clone, PartialEq)]
enum Part {
    All,
    Unread,
    Favourites,
    People,
    Groups,
    LowPriority,
    /// The rooms of a space.
    Space {
        id: OwnedRoomId,
        name: String,
        rooms: Vec<OwnedRoomId>,
    },
}

impl Part {
    fn name(&self) -> &str {
        match self {
            Self::All => "All rooms",
            Self::Unread => "Unread",
            Self::Favourites => "Favourites",
            Self::People => "People",
            Self::Groups => "Groups",
            Self::LowPriority => "Low priority",
            Self::Space { name, .. } => name,
        }
    }

    fn filter(&self) -> BoxedFilterFn {
        match self {
            Self::All => Box::new(new_filter_not(Box::new(new_filter_low_priority()))),
            Self::Unread => Box::new(new_filter_any(vec![
                Box::new(new_filter_read_receipts(ReadReceiptsCategory::Messages)),
                Box::new(new_filter_invite()),
            ])),
            Self::Favourites => Box::new(new_filter_favourite()),
            Self::People => Box::new(new_filter_category(RoomCategory::People)),
            Self::Groups => Box::new(new_filter_category(RoomCategory::Group)),
            Self::LowPriority => Box::new(new_filter_low_priority()),
            Self::Space { rooms, .. } => Box::new(new_filter_identifiers(rooms.clone())),
        }
    }
}

/// What a row shows of a room.
#[derive(Clone, PartialEq)]
struct Summary {
    id: OwnedRoomId,
    name: String,
    picture: Option<OwnedMxcUri>,
    news: String,
    time: String,
    mark: Mark,
    favourite: bool,
    low_priority: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Read,
    /// New messages that the settings of the user keep quiet.
    Unread,
    Notified(u64),
    Invited,
}

impl Summary {
    async fn of(room: &Room) -> Self {
        let mut picture = room.avatar_url();
        let direct = room.is_direct().await.unwrap_or_default();
        if picture.is_none() && direct {
            picture = room
                .heroes()
                .await
                .into_iter()
                .next()
                .and_then(|hero| hero.avatar_url);
        }
        let (news, time) = match room.latest_event().await {
            LatestEventValue::None => ("No messages yet".into(), String::new()),
            LatestEventValue::Remote {
                timestamp,
                sender,
                is_own,
                profile,
                content,
            } => {
                let who = if is_own {
                    "You".into()
                } else {
                    describe::sender(&sender, &profile)
                };
                (
                    describe::news(&who, &content, is_own || !direct),
                    describe::when(timestamp),
                )
            }
            LatestEventValue::RemoteInvite {
                inviter,
                inviter_profile,
            } => {
                let who = inviter.map(|user| describe::sender(&user, &inviter_profile));
                (describe::invitation(who.as_deref()), String::new())
            }
            LatestEventValue::Local {
                timestamp,
                content,
                state,
                ..
            } => {
                let text = describe::content("You", &content);
                let text = match state {
                    LatestEventValueLocalState::CannotBeSent => format!("Not sent: {text}"),
                    LatestEventValueLocalState::IsSending
                    | LatestEventValueLocalState::HasBeenSent => format!("You: {text}"),
                };
                (text, describe::when(timestamp))
            }
        };
        Self {
            id: room.room_id().to_owned(),
            name: name(room),
            picture,
            news,
            time,
            favourite: room.is_favourite(),
            low_priority: room.is_low_priority(),
            mark: match room.num_unread_notifications() {
                _ if room.state() == RoomState::Invited => Mark::Invited,
                0 if room.is_marked_unread() || room.num_unread_messages() > 0 => Mark::Unread,
                0 => Mark::Read,
                count => Mark::Notified(count),
            },
        }
    }
}

pub fn name(room: &Room) -> String {
    room.cached_display_name()
        .map_or_else(|| "New room".to_owned(), |name| name.to_string())
}

#[component]
pub fn Rooms(account: Account) -> impl IntoView {
    let account = stored(account);
    ux! {
        Stack {
            title: "Snug",
            action: (icons::USER, "Accounts", || sheet(|| ux! {
                Stack { title: "Accounts", Profiles {} }
            })),
            action: (icons::EDIT, "New chat", move || {
                push("New chat", move || ux! { NewChat { account: account.get() } })
            }),
            RoomList { account: account.get() }
        }
    }
}

#[component]
fn RoomList(account: Account) -> impl IntoView {
    let rooms = Rows::<Summary>::new();
    let loaded = signal(Load::<()>::Loading);
    let search = signal(String::new());
    let part = signal(Part::All);
    let busy = signal(false);
    let spaces = signal(Vec::<Part>::new());
    let from = account.client.clone();
    spawn(async move {
        let service = SpaceService::new(from).await;
        service.space_filters().await;
        let (mut all, mut changes) = service.subscribe_to_space_filters().await;
        loop {
            let top = all.iter().filter(|space| space.level == 0);
            spaces.set(
                top.map(|space| Part::Space {
                    id: space.space_room.room_id.clone(),
                    name: space.space_room.display_name.clone(),
                    rooms: space.descendants.clone(),
                })
                .collect(),
            );
            let Some(news) = changes.next().await else {
                return;
            };
            news.into_iter().for_each(|change| change.apply(&mut all));
        }
    });
    let offline = signal(false);
    // The furthest row that was on the screen: the list grows before the user gets to its end.
    let furthest = signal(0_usize);
    let client = account.client.clone();
    let mut asking = Box::pin(verification::requests(&client));
    spawn(async move {
        while let Some(request) = asking.next().await {
            sheet(move || ux! { Stack { title: "Compare", Verify { request: request.clone() } } });
        }
    });

    let mut state = account.sync.state();
    let queue = account.client.clone();
    spawn(async move {
        let mut now = Some(state.get());
        while let Some(state_now) = now {
            offline.set(matches!(state_now, State::Offline));
            if matches!(state_now, State::Running) {
                // A message that failed without a connection has stopped the queue.
                queue.send_queue().set_enabled(true).await;
            }
            now = state.next().await;
        }
    });
    let account = stored(account);
    spawn(async move {
        if let Err(error) = follow(account.get(), rooms, loaded, (search, part), furthest).await {
            loaded.set(Load::Failed(explain(&error)));
        }
    });

    let parts = move || {
        let mut all = vec![
            Part::All,
            Part::Unread,
            Part::Favourites,
            Part::People,
            Part::Groups,
            Part::LowPriority,
        ];
        all.extend(spaces.get());
        all
    };
    let has_rooms = memo(move || match loaded.get() {
        Load::Ready(()) => Load::Ready(rooms.count() > 0),
        Load::Loading => Load::Loading,
        Load::Failed(error) => Load::Failed(error),
    });

    ux! {
        View {
            grow: 1,
            background: Color::Background,
            View {
                padding_x: space::M,
                padding_y: space::S,
                SearchField { label: "Search rooms", value: search }
            }
            Row {
                menu: move || {
                    let parts = parts().into_iter();
                    parts
                        .map(|entry| {
                            let name = entry.name().to_owned();
                            let chosen = part.get() == entry;
                            MenuItem::new(name, move || part.set(entry.clone())).checked(chosen)
                        })
                        .collect::<Vec<_>>()
                },
                label: "Which rooms to show",
                padding_x: space::M,
                padding_bottom: space::S,
                gap: space::XS,
                align: Align::Center,
                Text {
                    font_size: size::BODY,
                    weight: Weight::Semibold,
                    text: move || part.with(|part| part.name().to_owned()),
                }
                Icon { path: icons::CHEVRON_DOWN, size: 16 }
            }
            if let Part::Space { id, name, .. } = part.get() {
                View {
                    padding_x: space::M,
                    Button {
                        on_click: move || spaces::show(&account.get(), id.clone(), &name),
                        "All rooms of this space"
                    }
                }
            }
            SafetyBanner { client: client }
            if offline.get() {
                View {
                    padding_bottom: space::S,
                    align: Align::Center,
                    Text {
                        font_size: size::SMALL,
                        color: Color::SecondaryText,
                        "No connection. New messages come when it is back."
                    }
                }
            }
            match has_rooms.get() {
                Load::Loading => { Waiting {} }
                Load::Failed(error) => {
                    Notice { icon: icons::ALERT, title: "The rooms did not load", text: error }
                }
                Load::Ready(false) => {
                    if search.with(String::is_empty) && part.get() != Part::All {
                        Notice {
                            icon: icons::MAIL,
                            title: "Nothing here",
                            text: "No room belongs to this part of the list.",
                        }
                    } else if search.with(String::is_empty) {
                        Notice {
                            icon: icons::MAIL,
                            title: "No rooms yet",
                            text: "Start a chat with somebody, or join a room.",
                        }
                    } else {
                        Notice {
                            icon: icons::SEARCH,
                            title: "No room with this name",
                            text: "Try a part of the name.",
                        }
                    }
                }
                Load::Ready(true) => {
                    List {
                        grow: 1,
                        separators: false,
                        row_padding: 0,
                        count: move || rooms.count(),
                        row: move |index: Signal<usize>| {
                            effect(move || {
                                if index.get() > furthest.get_untracked() {
                                    furthest.set(index.get())
                                }
                            });
                            ux! {
                                RoomRow {
                                    busy: busy,
                                    client: account.get().client,
                                    room: memo(move || rooms.get(index.get())),
                                }
                            }
                        },
                        on_select: move |index: usize| {
                            let account = account.get();
                            if let Some(room) = rooms
                                .get(index)
                                .and_then(|room| account.client.get_room(&room.id))
                            {
                                room::open(&account, &room);
                            }
                        },
                    }
                }
            }
        }
    }
}

/// Keeps the list as the server and the search field say.
async fn follow(
    account: Account,
    shown: Rows<Summary>,
    loaded: Signal<Load<()>>,
    (search, part): (Signal<String>, Signal<Part>),
    furthest: Signal<usize>,
) -> Result<(), Error> {
    let list = account.sync.room_list_service().all_rooms().await?;
    let (changes, control) = list.entries_with_dynamic_adapters(PAGE);
    pin_mut!(changes);
    let control = Rc::new(control);
    effect({
        let control = control.clone();
        move || {
            let mut filters: Vec<BoxedFilterFn> = vec![
                Box::new(new_filter_non_left()),
                Box::new(new_filter_not(Box::new(new_filter_space()))),
                Box::new(new_filter_deduplicate_versions()),
            ];
            let words = search.get();
            // A search looks at all rooms, whatever part is shown.
            if words.trim().is_empty() {
                filters.push(part.get().filter());
            } else {
                filters.push(Box::new(new_filter_normalized_match_room_name(
                    words.trim(),
                )));
            }
            control.set_filter(Box::new(new_filter_all(filters)));
        }
    });
    effect(move || {
        // Only a new furthest row asks for more, not the rooms that come.
        if furthest.get() + PAGE / 2 > uxide::untrack(|| shown.count()) {
            control.add_one_page();
        }
    });

    let mut rooms = Vector::<RoomListItem>::new();
    while let Some(changes) = changes.next().await {
        for change in changes {
            change.apply(&mut rooms);
        }
        if rooms.is_empty() && matches!(loaded.get_untracked(), Load::Loading) {
            // Nothing yet says something only after the server has answered. The list hears of
            // that from sliding sync, and the client from both kinds.
            let mut state = list.loading_state();
            let listed =
                async { while let Some(RoomListLoadingState::NotLoaded) = state.next().await {} };
            select(pin!(listed), pin!(account.client.wait_for_sync())).await;
        }
        let summaries = join_all(rooms.iter().map(|room| Summary::of(room))).await;
        shown.update(|rooms| *rooms = summaries.into());
        loaded.set(Load::Ready(()));
    }
    Ok(())
}

#[component]
fn RoomRow(
    client: matrix_sdk::Client,
    room: Signal<Option<Summary>>,
    busy: Signal<bool>,
) -> impl IntoView {
    let from = client.clone();
    let menu = move || {
        let shown = room.get();
        let known = shown.as_ref().and_then(|room| from.get_room(&room.id));
        shown
            .zip(known)
            .map(|(shown, room)| menu(&shown, &room, busy))
            .unwrap_or_default()
    };
    let part = move |read: fn(&Summary) -> String| {
        move || room.with(|room| room.as_ref().map(read).unwrap_or_default())
    };
    let mark = memo(move || room.with(|room| room.as_ref().map_or(Mark::Read, |room| room.mark)));
    ux! {
        Row {
            context_menu: menu,
            padding_x: space::M,
            padding_y: space::S,
            gap: space::M,
            align: Align::Center,
            Avatar {
                client: client,
                name: memo(part(|room| room.name.clone())),
                picture: memo(move || {
                    room.with(|room| room.as_ref().and_then(|room| room.picture.clone()))
                }),
                size: PICTURE,
            }
            View {
                grow: 1,
                gap: space::XS,
                Row {
                    gap: space::S,
                    align: Align::Center,
                    Text {
                        grow: 1,
                        max_lines: 1,
                        font_size: size::BODY,
                        weight: Weight::Semibold,
                        text: part(|room| room.name.clone()),
                    }
                    Text {
                        font_size: size::SMALL,
                        color: Color::SecondaryText,
                        text: part(|room| room.time.clone()),
                    }
                }
                Row {
                    gap: space::S,
                    align: Align::Center,
                    Text {
                        grow: 1,
                        max_lines: 1,
                        font_size: size::BODY,
                        color: Color::SecondaryText,
                        text: part(|room| room.news.clone()),
                    }
                    match mark.get() {
                        Mark::Read => {}
                        Mark::Unread => {
                            View {
                                width: 10,
                                height: 10,
                                corner_radius: 5,
                                background: Color::SecondaryText,
                                label: "Unread",
                            }
                        }
                        Mark::Notified(count) => { Badge { text: count.to_string() } }
                        Mark::Invited => { Badge { text: "New" } }
                    }
                }
            }
        }
    }
}

/// What can be done with a room without opening it.
fn menu(shown: &Summary, room: &Room, busy: Signal<bool>) -> Vec<MenuItem> {
    if shown.mark == Mark::Invited {
        return Vec::new();
    }
    let item = |name: &str, work: fn(Room) -> Pin<Box<dyn Future<Output = Result<(), Error>>>>| {
        let room = room.clone();
        MenuItem::new(name, move || {
            run(busy, "That did not work", work(room.clone()))
        })
    };
    vec![
        if shown.mark == Mark::Read {
            item("Mark as unread", |room| {
                Box::pin(async move { Ok(room.set_unread_flag(true).await?) })
            })
        } else {
            item("Mark as read", |room| {
                Box::pin(async move {
                    room.set_unread_flag(false).await?;
                    let timeline = room.timeline().await?;
                    timeline.mark_as_read(ReceiptType::Read).await?;
                    Ok(())
                })
            })
        },
        item("Favourite", |room| {
            Box::pin(async move { Ok(room.set_is_favourite(!room.is_favourite(), None).await?) })
        })
        .checked(shown.favourite),
        item("Low priority", |room| {
            Box::pin(async move {
                Ok(room
                    .set_is_low_priority(!room.is_low_priority(), None)
                    .await?)
            })
        })
        .checked(shown.low_priority),
        item("Leave", |room| {
            Box::pin(async move {
                let sure = Dialog::new("Leave the room?")
                    .message("To come back to a private room, somebody has to invite you.")
                    .action("Leave")
                    .destructive();
                if sure.await {
                    room.leave().await?;
                }
                Ok(())
            })
        })
        .destructive(),
    ]
}

/// A pill: its corners are half as high as it is. A larger radius looks bent on iOS, see
/// UXIDE-NOTES.md, so the height is fixed and the text in it does not grow.
#[component]
fn Badge(text: String) -> impl IntoView {
    const HEIGHT: f64 = 22.0;
    ux! {
        View {
            background: LIME,
            corner_radius: HEIGHT / 2.0,
            height: HEIGHT,
            min_width: HEIGHT,
            padding_x: 7,
            align: Align::Center,
            justify: Justify::Center,
            Text {
                font_size: size::SMALL,
                max_scale: 1,
                weight: Weight::Semibold,
                color: INK,
                "{text}"
            }
        }
    }
}
