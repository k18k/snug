//! What a room is: its name, its people, and the settings of the user for it.

use matrix_sdk::{
    Room, RoomMemberships,
    encryption::VerificationState,
    notification_settings::RoomNotificationMode,
    room::RoomMember,
    ruma::{
        OwnedMxcUri, OwnedUserId, UserId,
        api::client::membership::invite_user::v3::{InvitationRecipient, InviteUserId, Request},
        events::{StateEventType, room::member::MembershipState},
    },
};
use uxide::prelude::*;

use crate::{
    account::Account,
    action::run,
    error::{Error, explain},
    look_back::{Search, Threads},
    media::Avatar,
    people::{Address, Finder, Line, Scope},
    room::{self, Focus},
    rooms,
    ui::{Field, FieldKind, Form, MainButton, Note, size, space},
    verification::Verify,
};

const PROBLEM: &str = "That did not work";

/// What a row shows of a member.
#[derive(Clone, PartialEq)]
struct Person {
    id: OwnedUserId,
    name: String,
    picture: Option<OwnedMxcUri>,
    role: &'static str,
}

/// What the user may do in the room.
#[derive(Clone, Copy, Default, PartialEq)]
struct Rights {
    edit: bool,
    invite: bool,
    remove: bool,
}

#[component]
pub fn Details(account: Account, room: Room) -> impl IntoView {
    let name = signal(rooms::name(&room));
    let topic = signal(room.topic().unwrap_or_default());
    let picture = signal(room.avatar_url());
    let people = signal(Load::<Vec<Person>>::Loading);
    let rights = signal(Rights::default());
    let encrypted = room.encryption_state().is_encrypted();
    let client = room.client();
    let (account, room) = (stored(account), stored(room));
    let busy = signal(false);

    spawn(async move {
        let room = room.get();
        let mut changes = room.room_member_updates_sender.subscribe();
        loop {
            match load(&room).await {
                Ok((all, own)) => {
                    people.set(Load::Ready(all));
                    rights.set(own);
                }
                Err(error) => people.set(Load::Failed(explain(&error))),
            }
            if changes.recv().await.is_err() {
                return;
            }
        }
    });
    on_return(move || {
        let room = room.get();
        name.set(rooms::name(&room));
        topic.set(room.topic().unwrap_or_default());
    });

    let edit = move || {
        push(
            "Name and topic",
            move || ux! { Edit { room: room.get(), name: name, topic: topic } },
        )
    };
    let invite = move || push("Invite people", move || ux! { Invite { room: room.get() } });
    let leave = move || {
        confirm(
            "Leave the room?",
            "To come back to a private room, somebody has to invite you.",
            move || {
                run(busy, PROBLEM, async move {
                    room.get().leave().await?;
                    pop_to_root();
                    Ok(())
                })
            },
        )
    };

    let search = move || {
        push("Search", move || {
            ux! {
                Search { account: account.get(), room: Some(room.get()) }
            }
        })
    };
    let threads = move || {
        push("Threads", move || {
            ux! {
                Threads { account: account.get(), room: room.get() }
            }
        })
    };
    let pinned = move || room::show(&account.get(), &room.get(), Focus::Pinned);

    ux! {
        Form {
            View {
                align: Align::Center,
                gap: space::S,
                Avatar { client: client.clone(), name: name, picture: picture, size: 72 }
                Text {
                    font_size: size::HEADING,
                    weight: Weight::Semibold,
                    align: Align::Center,
                    "{name}"
                }
                if !topic.with(String::is_empty) { Note { text: topic.get() } }
                Text {
                    font_size: size::SMALL,
                    color: Color::SecondaryText,
                    align: Align::Center,
                    text: if encrypted {
                        "Encrypted: only the people here can read the messages"
                    } else {
                        "Not encrypted"
                    },
                }
            }
            if rights.get().edit { Button { on_click: edit, "Change name and topic" } }
            Notify { room: room.get() }
            Row {
                wrap: true,
                gap: space::M,
                Button { on_click: search, "Search" }
                Button { on_click: threads, "Threads" }
                Button { on_click: pinned, "Pinned messages" }
            }
            match people.get() {
                Load::Loading => { Spinner { label: "Loading the people" } }
                Load::Failed(error) => { Note { text: error } }
                Load::Ready(people) => {
                    Row {
                        align: Align::Center,
                        Text {
                            grow: 1,
                            font_size: size::BODY,
                            weight: Weight::Semibold,
                            text: format!("People ({})", people.len()),
                        }
                        if rights.get().invite { Button { on_click: invite, "Invite" } }
                    }
                    View {
                        for person in people.clone() {
                            Member {
                                account: account.get(),
                                room: room.get(),
                                person: person,
                                may_remove: rights.get().remove,
                            }
                        }
                    }
                }
            }
            Button { on_click: leave, "Leave the room" }
        }
    }
}

async fn load(room: &Room) -> Result<(Vec<Person>, Rights), Error> {
    let mut members = room.members(RoomMemberships::ACTIVE).await?;
    let own = members
        .iter()
        .find(|member| member.is_account_user())
        .map(|own| Rights {
            edit: own.can_send_state(StateEventType::RoomName),
            invite: own.can_invite(),
            remove: own.can_kick(),
        });
    members.sort_by_key(|member| {
        (
            std::cmp::Reverse(member.power_level()),
            member.name().to_lowercase(),
        )
    });
    Ok((
        members.iter().map(person).collect(),
        own.unwrap_or_default(),
    ))
}

fn person(member: &RoomMember) -> Person {
    Person {
        id: member.user_id().to_owned(),
        name: member.name().to_owned(),
        picture: member.avatar_url().map(ToOwned::to_owned),
        role: match (member.membership(), member.can_kick()) {
            (MembershipState::Invite, _) => "Invited",
            (_, true) => "Looks after the room",
            _ => "",
        },
    }
}

#[component]
fn Member(account: Account, room: Room, person: Person, may_remove: bool) -> impl IntoView {
    let client = room.client();
    let me = *room.own_user_id() == person.id;
    let detail = if person.role.is_empty() {
        person.id.to_string()
    } else {
        format!("{} · {}", person.role, person.id)
    };
    let shown = stored((
        client,
        if me {
            format!("{} (you)", person.name)
        } else {
            person.name.clone()
        },
        detail,
        person.picture.clone(),
    ));
    let line = move || {
        let (client, name, detail, picture) = shown.get();
        ux! { Line { client: client, name: name, detail: detail, picture: picture } }
    };
    let here = stored((account, room, person));
    let busy = signal(false);
    let write = move || {
        run(busy, PROBLEM, async move {
            let (account, _, person) = here.get();
            let room = room::direct(&account.client, &person.id).await?;
            pop_to_root();
            room::open(&account, &room);
            Ok(())
        })
    };
    let verify = move || {
        run(busy, PROBLEM, async move {
            let (account, _, person) = here.get();
            let identity = account
                .client
                .encryption()
                .request_user_identity(&person.id)
                .await?;
            let request = identity
                .ok_or("This person has no keys yet.")?
                .request_verification()
                .await?;
            sheet(move || ux! { Stack { title: "Compare", Verify { request: request.clone() } } });
            Ok(())
        })
    };
    let remove = move || {
        let (_, room, person) = here.get();
        confirm(
            "Remove from the room?",
            &format!("{} can come back only when invited.", person.name),
            move || {
                let (room, id) = (room.clone(), person.id.clone());
                run(busy, PROBLEM, async move {
                    Ok(room.kick_user(&id, None).await?)
                })
            },
        )
    };
    let actions = move || {
        let mut actions = Vec::new();
        if !me {
            actions.push(MenuItem::new("Write a message", write));
            actions.push(MenuItem::new("Compare emojis", verify));
            if may_remove {
                actions.push(MenuItem::new("Remove from the room", remove).destructive());
            }
        }
        actions
    };
    ux! {
        if me {
            { line() }
        } else {
            View { menu: actions, { line() } }
        }
    }
}

/// When the room may disturb.
#[component]
fn Notify(room: Room) -> impl IntoView {
    let mode = signal(None::<RoomNotificationMode>);
    let room = stored(room);
    spawn(async move { mode.set(room.get().notification_mode().await) });
    let choose = move |wanted: RoomNotificationMode| {
        let before = mode.get();
        mode.set(Some(wanted));
        spawn(async move {
            let room = room.get();
            let settings = room.client().notification_settings().await;
            if let Err(error) = settings
                .set_room_notification_mode(room.room_id(), wanted)
                .await
            {
                mode.set(before);
                alert("That did not work", &error);
            }
        });
    };
    let options = [
        (RoomNotificationMode::AllMessages, "Every message"),
        (
            RoomNotificationMode::MentionsAndKeywordsOnly,
            "When somebody mentions you",
        ),
        (RoomNotificationMode::Mute, "Never"),
    ];
    let items = move || {
        options.map(|(option, name)| {
            MenuItem::new(name, move || choose(option)).checked(mode.get() == Some(option))
        })
    };
    ux! {
        Row {
            menu: items,
            padding_y: space::S,
            gap: space::S,
            align: Align::Center,
            Icon { path: icons::BELL, size: 20, color: Color::SecondaryText }
            Text { grow: 1, font_size: size::BODY, "Notify me" }
            Text {
                font_size: size::BODY,
                color: Color::SecondaryText,
                text: move || {
                    options
                        .iter()
                        .find(|(option, _)| mode.get() == Some(*option))
                        .map_or("", |(_, name)| name)
                },
            }
        }
    }
}

#[component]
fn Invite(room: Room) -> impl IntoView {
    let client = room.client();
    let room = stored(room);
    let busy = signal(false);
    let pick = move |address: Address| {
        if let Address::Person(user) = address {
            run(busy, PROBLEM, async move {
                invite_to(&room.get(), &user).await?;
                pop();
                Ok(())
            });
        }
    };
    ux! { Form { Finder { client: client, scope: Scope::People, on_pick: pick } } }
}

/// Whoever is invited can also read what was said before, if the room allows it. The SDK shares
/// the keys for that from a verified device only, and otherwise fails instead of inviting.
async fn invite_to(room: &Room, user: &UserId) -> matrix_sdk::Result<()> {
    match room.client().encryption().verification_state().get() {
        VerificationState::Verified => room.invite_user_by_id(user).await,
        VerificationState::Unverified | VerificationState::Unknown => {
            let recipient = InvitationRecipient::UserId(InviteUserId::new(user.to_owned()));
            room.client()
                .send(Request::new(room.room_id().to_owned(), recipient))
                .await?;
            Ok(())
        }
    }
}

#[component]
fn Edit(room: Room, name: Signal<String>, topic: Signal<String>) -> impl IntoView {
    let (new_name, new_topic) = (signal(name.get()), signal(topic.get()));
    let busy = signal(false);
    let room = stored(room);
    let save = move || {
        run(busy, PROBLEM, async move {
            let room = room.get();
            if new_name.get() != name.get() {
                room.set_name(new_name.get()).await?;
                name.set(new_name.get());
            }
            if new_topic.get() != topic.get() {
                room.set_room_topic(&new_topic.get()).await?;
                topic.set(new_topic.get());
            }
            pop();
            Ok(())
        });
    };
    ux! {
        Form {
            Field { label: "Name", value: new_name, kind: FieldKind::Text }
            Field { label: "Topic", value: new_topic, kind: FieldKind::Text }
            MainButton { text: "Save", busy: busy, on_click: save }
        }
    }
}
