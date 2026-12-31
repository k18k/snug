//! Finding people and public rooms, and the row that shows one.

use std::rc::Rc;

use matrix_sdk::{
    Client,
    room_directory_search::RoomDirectorySearch,
    ruma::{OwnedMxcUri, OwnedRoomOrAliasId, OwnedServerName, OwnedUserId},
};
use uxide::prelude::*;

use crate::{
    error::{Error, explain},
    media::Avatar,
    ui::{Field, FieldKind, Note, SearchField, size, space},
};

const MOST: u32 = 20;

#[derive(Clone, PartialEq)]
pub enum Address {
    Person(OwnedUserId),
    /// With the server that knows it.
    Room(OwnedRoomOrAliasId, Option<OwnedServerName>),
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
    let elsewhere = signal(false);
    let server = signal(String::new());
    effect(move || {
        let wanted = (words.get(), server.get());
        spawn(async move {
            // Not for every letter.
            sleep(300).await;
            let now = || (words.get_untracked(), server.get_untracked());
            if now() != wanted {
                return;
            }
            let place = OwnedServerName::try_from(wanted.1.trim()).ok();
            let result = find(&client.get(), wanted.0.trim(), scope, place).await;
            if now() == wanted {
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
            if scope == Scope::PeopleAndRooms {
                if elsewhere.get() {
                    Field {
                        label: "Server with public rooms, such as matrix.org",
                        value: server,
                        kind: FieldKind::Address,
                    }
                } else {
                    Button {
                        on_click: move || elsewhere.set(true),
                        "Public rooms of another server"
                    }
                }
            }
            match found.get() {
                Load::Ready(found) if found.is_empty() => {
                    if !words.with(String::is_empty) || !server.with(String::is_empty) {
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

/// `server` is another one than that of the user, whose public rooms are wanted.
async fn find(
    client: &Client,
    words: &str,
    scope: Scope,
    server: Option<OwnedServerName>,
) -> Result<Vec<Found>, Error> {
    let mut found = Vec::new();
    if words.is_empty() && server.is_none() {
        return Ok(found);
    }
    // The people come from the own server only.
    let limit = if server.is_none() { MOST } else { 0 };
    let people = async {
        if limit == 0 {
            return Ok(Vec::new());
        }
        Ok::<_, Error>(client.search_users(words, limit.into()).await?.results)
    };
    for user in people.await? {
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
            .search(
                Some(words.trim_start_matches('#').to_owned()).filter(|words| !words.is_empty()),
                MOST,
                server.clone(),
            )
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
                address: Address::Room(address, server.clone()),
            });
        }
    }
    // A full address works also for what the server has not heard of.
    let typed = match (
        OwnedUserId::try_from(words),
        OwnedRoomOrAliasId::try_from(words),
    ) {
        (Ok(user), _) => Some(Address::Person(user)),
        (_, Ok(room)) if scope == Scope::PeopleAndRooms => Some(Address::Room(room, None)),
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
