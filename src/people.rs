//! Finding people and public rooms, and the row that shows one.

use std::rc::Rc;

use matrix_sdk::{
    Client,
    room_directory_search::RoomDirectorySearch,
    ruma::{OwnedMxcUri, OwnedRoomOrAliasId, OwnedUserId},
};
use uxide::prelude::*;

use crate::{
    error::{Error, explain},
    media::Avatar,
    ui::{Note, SearchField, size, space},
};

const MOST: u32 = 20;

#[derive(Clone, PartialEq)]
pub enum Address {
    Person(OwnedUserId),
    Room(OwnedRoomOrAliasId),
}

#[derive(Clone, PartialEq)]
struct Found {
    address: Address,
    name: String,
    detail: String,
    picture: Option<OwnedMxcUri>,
}

/// What happens with the one that the user chooses.
#[derive(Clone)]
pub struct Pick(Rc<dyn Fn(Address)>);

impl<F: Fn(Address) + 'static> From<F> for Pick {
    fn from(pick: F) -> Self {
        Self(Rc::new(pick))
    }
}

/// Where to look.
#[derive(Clone, Copy, PartialEq)]
pub enum Scope {
    People,
    PeopleAndRooms,
}

/// A search field and what the server knows under these words.
#[component]
pub fn Finder(client: Client, scope: Scope, on_pick: Pick) -> impl IntoView {
    let words = signal(String::new());
    let found = signal(Load::Ready(Vec::<Found>::new()));
    let (client, on_pick) = (stored(client), stored(on_pick));
    effect(move || {
        let wanted = words.get();
        spawn(async move {
            // Not for every letter.
            sleep(300).await;
            if words.get_untracked() != wanted {
                return;
            }
            let result = find(&client.get(), wanted.trim(), scope).await;
            if words.get_untracked() == wanted {
                found.set(result.map_or_else(|error| Load::Failed(explain(&error)), Load::Ready));
            }
        });
    });
    let label = match scope {
        Scope::People => "Name or @name:server",
        Scope::PeopleAndRooms => "Name, @name:server or #room:server",
    };
    ux! {
        View {
            gap: space::S,
            SearchField { label: label, value: words }
            match found.get() {
                Load::Ready(found) if found.is_empty() => {
                    if !words.with(String::is_empty) {
                        Note {
                            text:
                                "Nothing found. A full address always works, such as @name:server.",
                        }
                    }
                }
                Load::Loading => { Spinner { label: "Searching" } }
                Load::Failed(error) => { Note { text: error } }
                Load::Ready(found) => {
                    for entry in found.clone() {
                        View {
                            on_click: {
                                let address = entry.address.clone();
                                move || (on_pick.get().0)(address.clone())
                            },
                            Line {
                                client: client.get(),
                                name: entry.name.clone(),
                                detail: entry.detail.clone(),
                                picture: entry.picture.clone(),
                            }
                        }
                    }
                }
            }
        }
    }
}

async fn find(client: &Client, words: &str, scope: Scope) -> Result<Vec<Found>, Error> {
    let mut found = Vec::new();
    if words.is_empty() {
        return Ok(found);
    }
    for user in client.search_users(words, MOST.into()).await?.results {
        found.push(Found {
            name: user
                .display_name
                .unwrap_or_else(|| user.user_id.localpart().to_owned()),
            detail: user.user_id.to_string(),
            picture: user.avatar_url,
            address: Address::Person(user.user_id),
        });
    }
    if scope == Scope::PeopleAndRooms {
        let mut directory = RoomDirectorySearch::new(client.clone());
        directory
            .search(Some(words.trim_start_matches('#').to_owned()), MOST, None)
            .await?;
        for room in directory.results().0 {
            let address = room
                .alias
                .clone()
                .map_or_else(|| room.room_id.clone().into(), Into::into);
            found.push(Found {
                name: room
                    .name
                    .unwrap_or_else(|| OwnedRoomOrAliasId::to_string(&address)),
                detail: room
                    .topic
                    .unwrap_or_else(|| format!("{} people", room.joined_members)),
                picture: room.avatar_url,
                address: Address::Room(address),
            });
        }
    }
    // A full address works also for what the server has not heard of.
    let typed = match (
        OwnedUserId::try_from(words),
        OwnedRoomOrAliasId::try_from(words),
    ) {
        (Ok(user), _) => Some(Address::Person(user)),
        (_, Ok(room)) if scope == Scope::PeopleAndRooms => Some(Address::Room(room)),
        _ => None,
    };
    if let Some(address) = typed.filter(|typed| !found.iter().any(|found| found.address == *typed))
    {
        found.insert(
            0,
            Found {
                address,
                name: words.to_owned(),
                detail: "Use this address".into(),
                picture: None,
            },
        );
    }
    Ok(found)
}

/// A person or a room: picture, name, and one quiet line.
#[component]
pub fn Line(
    client: Client,
    name: String,
    detail: String,
    picture: Option<OwnedMxcUri>,
) -> impl IntoView {
    ux! {
        Row {
            padding_y: space::S,
            gap: space::M,
            align: Align::Center,
            Avatar {
                client: client,
                name: signal(name.clone()),
                picture: signal(picture),
                size: 40,
            }
            View {
                grow: 1,
                gap: 2,
                Text { font_size: size::BODY, weight: Weight::Medium, max_lines: 1, "{name}" }
                Text {
                    font_size: size::SMALL,
                    color: Color::SecondaryText,
                    max_lines: 1,
                    "{detail}"
                }
            }
        }
    }
}
