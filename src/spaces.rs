//! Spaces: rooms that belong together.

use matrix_sdk::{
    Client, RoomState,
    ruma::{
        OwnedMxcUri, OwnedRoomId, OwnedRoomOrAliasId, OwnedServerName,
        api::client::room::create_room::v3::{CreationContent, Request, RoomPreset},
        room::RoomType,
        serde::Raw,
    },
};
use matrix_sdk_ui::spaces::{SpaceRoom, SpaceService};
use uxide::prelude::*;

use crate::{
    account::Account,
    action::run,
    error::{Error, explain},
    people::Line,
    room,
    ui::{Field, FieldKind, Form, MainButton, Note},
};

/// What a row shows of a room in a space, or of a space.
#[derive(Clone, PartialEq)]
struct Place {
    id: OwnedRoomId,
    name: String,
    detail: String,
    picture: Option<OwnedMxcUri>,
    via: Vec<OwnedServerName>,
    is_space: bool,
    joined: bool,
}

impl From<SpaceRoom> for Place {
    fn from(room: SpaceRoom) -> Self {
        let is_space = room.room_type == Some(RoomType::Space);
        let joined = room.state == Some(RoomState::Joined);
        let what = match (is_space, joined) {
            (true, _) => format!("Space · {} rooms", room.children_count),
            (false, true) => "Joined".into(),
            (false, false) => format!("{} people", room.num_joined_members),
        };
        Self {
            id: room.room_id,
            name: room.display_name,
            detail: room
                .topic
                .map_or(what.clone(), |topic| format!("{what} · {topic}")),
            picture: room.avatar_url,
            via: room.via,
            is_space,
            joined,
        }
    }
}

/// All rooms of a space, also those that the user has not joined.
#[component]
pub fn Space(account: Account, id: OwnedRoomId) -> impl IntoView {
    let places = signal(Load::<Vec<Place>>::Loading);
    let busy = signal(false);
    let client = account.client.clone();
    let space = id.clone();
    spawn(async move {
        places.set(match rooms_of(client, space).await {
            Ok(all) => Load::Ready(all),
            Err(error) => Load::Failed(explain(&error)),
        });
    });
    let here = stored((account, id));
    let open = move |place: Place| {
        let (account, _) = here.get();
        if place.is_space {
            return show(&account, place.id, &place.name);
        }
        run(busy, "That did not work", async move {
            let room = match account.client.get_room(&place.id).filter(|_| place.joined) {
                Some(room) => room,
                None => {
                    let id = OwnedRoomOrAliasId::from(place.id.clone());
                    account
                        .client
                        .join_room_by_id_or_alias(&id, &place.via)
                        .await?
                }
            };
            dismiss();
            room::open(&account, &room);
            Ok(())
        });
    };
    let leave = move || {
        confirm("Leave the space?", "You stay in its rooms.", move || {
            run(busy, "That did not work", async move {
                let (account, id) = here.get();
                if let Some(space) = account.client.get_room(&id) {
                    space.leave().await?;
                }
                pop_to_root();
                Ok(())
            });
        });
    };
    ux! {
        Form {
            match places.get() {
                Load::Loading => { Spinner { label: "Loading the rooms" } }
                Load::Failed(error) => { Note { text: error } }
                Load::Ready(places) if places.is_empty() => {
                    Note { text: "No rooms here yet. Add one from \"About this room\"." }
                }
                Load::Ready(places) => {
                    for place in places.clone() {
                        View {
                            on_click: {
                                let place = place.clone();
                                move || open(place.clone())
                            },
                            Line {
                                client: here.get().0.client,
                                name: place.name.clone(),
                                detail: place.detail.clone(),
                                picture: place.picture.clone(),
                            }
                        }
                    }
                }
            }
            Button { on_click: leave, "Leave the space" }
        }
    }
}

pub fn show(account: &Account, id: OwnedRoomId, name: &str) {
    let account = account.clone();
    push(
        name,
        move || ux! { Space { account: account.clone(), id: id.clone() } },
    );
}

async fn rooms_of(client: Client, id: OwnedRoomId) -> Result<Vec<Place>, Error> {
    let service = SpaceService::new(client).await;
    let list = service.space_room_list(id).await;
    list.paginate().await?;
    Ok(list.rooms().await.into_iter().map(Place::from).collect())
}

/// Chooses the space that a room is added to.
#[component]
pub fn AddToSpace(client: Client, room: OwnedRoomId) -> impl IntoView {
    let places = signal(None::<Vec<Place>>);
    let busy = signal(false);
    let from = client.clone();
    spawn(async move {
        let service = SpaceService::new(from).await;
        service.top_level_joined_spaces().await;
        let spaces = service.editable_spaces().await;
        places.set(Some(spaces.into_iter().map(Place::from).collect()));
    });
    let here = stored((client, room));
    let add = move |space: OwnedRoomId| {
        run(busy, "The room was not added", async move {
            let (client, room) = here.get();
            let service = SpaceService::new(client).await;
            service.top_level_joined_spaces().await;
            service.add_child_to_space(room, space).await?;
            pop();
            Ok(())
        });
    };
    ux! {
        Form {
            match places.get() {
                None => { Spinner { label: "Loading your spaces" } }
                Some(places) if places.is_empty() => {
                    Note { text: "You look after no space yet. \"New chat\" can make one." }
                }
                Some(places) => {
                    for place in places.clone() {
                        View {
                            on_click: {
                                let id = place.id.clone();
                                move || add(id.clone())
                            },
                            Line {
                                client: here.get().0,
                                name: place.name.clone(),
                                detail: place.detail.clone(),
                                picture: place.picture.clone(),
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn NewSpace(client: Client) -> impl IntoView {
    let (name, topic) = (signal(String::new()), signal(String::new()));
    let busy = signal(false);
    let client = stored(client);
    let create = move || {
        let wanted = name.get().trim().to_owned();
        if wanted.is_empty() {
            return alert("The space needs a name", "Others see it in their list.");
        }
        run(busy, "That did not work", async move {
            let mut kind = CreationContent::new();
            kind.room_type = Some(RoomType::Space);
            let mut request = Request::new();
            request.name = Some(wanted);
            request.topic = Some(topic.get()).filter(|topic| !topic.trim().is_empty());
            request.preset = Some(RoomPreset::PrivateChat);
            request.creation_content = Some(Raw::new(&kind)?);
            client.get().create_room(request).await?;
            pop_to_root();
            Ok(())
        });
    };
    ux! {
        Form {
            Note { text: "A space keeps rooms together, for a family, a club or a project." }
            Field { label: "Name", value: name, kind: FieldKind::Text }
            Field { label: "What is it about? (optional)", value: topic, kind: FieldKind::Text }
            MainButton { text: "Create the space", busy: busy, on_click: create }
        }
    }
}
