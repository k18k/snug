//! Finding what was said: searching the messages, and the threads of a room.

use matrix_sdk::{
    Room,
    ruma::{OwnedEventId, OwnedRoomId},
};
use matrix_sdk_ui::{
    search_service::{ResultType, SearchService},
    timeline::thread_list_service::ThreadListService,
};
use uxide::prelude::*;

use crate::{
    account::Account,
    describe,
    error::{Error, explain},
    people::Line,
    room::{self, Focus},
    rooms,
    ui::{Form, Note, SearchField},
};

/// One message that was found, and where it is.
#[derive(Clone, PartialEq)]
struct Hit {
    room: OwnedRoomId,
    event: OwnedEventId,
    title: String,
    text: String,
}

/// Searches the messages that this phone has, also encrypted ones; in one room or in all.
#[component]
pub fn Search(account: Account, room: Option<Room>) -> impl IntoView {
    let words = signal(String::new());
    let hits = signal(Load::Ready(Vec::<Hit>::new()));
    let here = stored((account.clone(), room.map(|room| room.room_id().to_owned())));
    effect(move || {
        let wanted = words.get().trim().to_owned();
        if wanted.is_empty() {
            return hits.set(Load::Ready(Vec::new()));
        }
        spawn(async move {
            // Not for every letter.
            sleep(400).await;
            if words.get_untracked().trim() != wanted {
                return;
            }
            hits.set(Load::Loading);
            let (account, room) = here.get();
            let found = search(&account, room, wanted.clone()).await;
            if words.get_untracked().trim() == wanted {
                hits.set(found.map_or_else(|error| Load::Failed(explain(&error)), Load::Ready));
            }
        });
    });
    ux! {
        Form {
            SearchField { label: "Search messages", value: words }
            match hits.get() {
                Load::Loading => { Spinner { label: "Searching" } }
                Load::Failed(error) => { Note { text: error } }
                Load::Ready(hits) if hits.is_empty() => {
                    Note {
                        text: if words.with(String::is_empty) {
                            "Finds what this phone has loaded. Older messages come in little by little."
                        } else {
                            "Nothing found on this phone."
                        },
                    }
                }
                Load::Ready(hits) => {
                    Hits { account: account.clone(), hits: hits, threads: false }
                }
            }
        }
    }
}

async fn search(
    account: &Account,
    room: Option<OwnedRoomId>,
    words: String,
) -> Result<Vec<Hit>, Error> {
    const ENOUGH: usize = 30;
    const PAGES: usize = 5;
    let service = SearchService::new(account.client.clone());
    service.set_query(words).await?;
    let mut hits = Vec::new();
    for _ in 0..PAGES {
        hits.clear();
        for ResultType::Message(found) in service.results().await {
            if room.as_ref().is_some_and(|room| *room != found.room_id) {
                continue;
            }
            let who = describe::sender(&found.sender, &found.sender_profile);
            let place = account.client.get_room(&found.room_id);
            let place = place.map(|room| rooms::name(&room)).unwrap_or_default();
            let when = describe::when(found.timestamp);
            hits.push(Hit {
                title: if room.is_some() {
                    format!("{who} · {when}")
                } else {
                    format!("{who} · {place} · {when}")
                },
                text: describe::content(&who, &found.content),
                room: found.room_id,
                event: found.event_id,
            });
        }
        if hits.len() >= ENOUGH {
            break;
        }
        service.paginate().await?;
    }
    Ok(hits)
}

/// The threads of a room, the one with the newest answer first.
#[component]
pub fn Threads(account: Account, room: Room) -> impl IntoView {
    let threads = signal(Load::<Vec<Hit>>::Loading);
    spawn(async move {
        threads.set(match list(&room).await {
            Ok(all) => Load::Ready(all),
            Err(error) => Load::Failed(explain(&error)),
        });
    });
    ux! {
        Form {
            match threads.get() {
                Load::Loading => { Spinner { label: "Loading the threads" } }
                Load::Failed(error) => { Note { text: error } }
                Load::Ready(all) if all.is_empty() => {
                    Note {
                        text: "No threads yet. \"Reply in a thread\" in the menu of a message begins one.",
                    }
                }
                Load::Ready(all) => { Hits { account: account.clone(), hits: all, threads: true } }
            }
        }
    }
}

async fn list(room: &Room) -> Result<Vec<Hit>, Error> {
    let service = ThreadListService::new(room.clone());
    service.paginate().await?;
    let hit = |thread: matrix_sdk_ui::timeline::thread_list_service::ThreadListItem| {
        let root = thread.root_event;
        let who = describe::sender(&root.sender, &root.sender_profile);
        let content = root.content.as_ref();
        Hit {
            room: room.room_id().to_owned(),
            event: root.event_id,
            title: content.map_or_else(String::new, |content| describe::news(&who, content, true)),
            text: format!("{} replies", thread.num_replies),
        }
    };
    Ok(service.items().into_iter().map(hit).collect())
}

#[component]
fn Hits(account: Account, hits: Vec<Hit>, threads: bool) -> impl IntoView {
    let account = stored(account);
    let open = move |hit: Hit| {
        let account = account.get();
        if let Some(room) = account.client.get_room(&hit.room) {
            let focus = if threads {
                Focus::Thread(hit.event)
            } else {
                Focus::Event(hit.event)
            };
            room::show(&account, &room, focus);
        }
    };
    ux! {
        View {
            for hit in hits.clone() {
                View {
                    on_click: {
                        let hit = hit.clone();
                        move || open(hit.clone())
                    },
                    Line {
                        client: account.get().client,
                        name: hit.text.clone(),
                        detail: hit.title.clone(),
                        picture: None,
                    }
                }
            }
        }
    }
}
