//! The list of rooms, the first screen of an account.

use std::{pin::pin, rc::Rc};

use futures_util::{
    StreamExt,
    future::{join_all, select},
    pin_mut,
};
use matrix_sdk::{
    Room, RoomState,
    ruma::{OwnedMxcUri, OwnedRoomId},
};
use matrix_sdk_ui::{
    eyeball_im::Vector,
    room_list_service::{RoomListItem, RoomListLoadingState, filters::*},
    sync_service::State,
    timeline::{LatestEventValue, LatestEventValueLocalState, RoomExt},
};
use uxide::prelude::*;

use crate::{
    account::Account,
    describe,
    error::{Error, explain},
    media::Avatar,
    new_chat::NewChat,
    profile::Profiles,
    room,
    rows::Rows,
    security::SafetyBanner,
    ui::{INK, LIME, Notice, SearchField, Waiting, size, space},
    verification::{self, Verify},
};

/// How many rooms the list gets at a time while the user scrolls.
const PAGE: usize = 50;
const PICTURE: f64 = 48.0;

/// What a row shows of a room.
#[derive(Clone, PartialEq)]
struct Summary {
    id: OwnedRoomId,
    name: String,
    picture: Option<OwnedMxcUri>,
    news: String,
    time: String,
    mark: Mark,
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
                let said = content.as_msglike().is_some() && (is_own || !direct);
                let text = describe::content(&who, &content);
                (
                    if said { format!("{who}: {text}") } else { text },
                    describe::when(timestamp),
                )
            }
            LatestEventValue::RemoteInvite {
                inviter,
                inviter_profile,
            } => {
                let who = inviter.map(|user| describe::sender(&user, &inviter_profile));
                (
                    format!("{} invites you", who.as_deref().unwrap_or("Somebody")),
                    String::new(),
                )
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
        if let Err(error) = follow(account.get(), rooms, loaded, search, furthest).await {
            loaded.set(Load::Failed(explain(&error)));
        }
    });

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
                    if search.with(String::is_empty) {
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
                                room::open(&account, room);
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
    search: Signal<String>,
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
            if !words.trim().is_empty() {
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
fn RoomRow(client: matrix_sdk::Client, room: Signal<Option<Summary>>) -> impl IntoView {
    let part = move |read: fn(&Summary) -> String| {
        move || room.with(|room| room.as_ref().map(read).unwrap_or_default())
    };
    let mark = memo(move || room.with(|room| room.as_ref().map_or(Mark::Read, |room| room.mark)));
    ux! {
        Row {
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
