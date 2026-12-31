//! One line of text for whatever can happen in a room, for previews, replies and notices.

use matrix_sdk::ruma::{MilliSecondsSinceUnixEpoch, UserId, events::room::message::MessageType};
use matrix_sdk_ui::timeline::{
    AnyOtherStateEventContentChange as State, MembershipChange, MsgLikeKind, Profile,
    TimelineDetails, TimelineItemContent,
};
use uxide::prelude::*;

pub fn sender(user: &UserId, profile: &TimelineDetails<Profile>) -> String {
    match profile {
        TimelineDetails::Ready(Profile {
            display_name: Some(name),
            ..
        }) => name.clone(),
        _ => user.localpart().to_owned(),
    }
}

pub fn invitation(who: Option<&str>) -> String {
    format!("{} invites you", who.unwrap_or("Somebody"))
}

/// What is new in a room. Not every message has to say who wrote it.
pub fn news(who: &str, new: &TimelineItemContent, name_sender: bool) -> String {
    let text = content(who, new);
    if name_sender && new.as_msglike().is_some() {
        format!("{who}: {text}")
    } else {
        text
    }
}

/// What was said, or what `who` has done.
pub fn content(who: &str, content: &TimelineItemContent) -> String {
    match content {
        TimelineItemContent::MsgLike(message) => match &message.kind {
            MsgLikeKind::Message(message) => match message.msgtype() {
                MessageType::Image(_) => "Photo".into(),
                MessageType::Video(_) => "Video".into(),
                MessageType::Audio(_) => "Sound".into(),
                MessageType::File(file) => file.filename().to_owned(),
                MessageType::Location(_) => "Place".into(),
                MessageType::Emote(_) => format!("* {who} {}", message.body()),
                _ => message.body().to_owned(),
            },
            MsgLikeKind::Sticker(sticker) => sticker.content().body.clone(),
            MsgLikeKind::Poll(_) => "Poll".into(),
            MsgLikeKind::Redacted => "Message deleted".into(),
            MsgLikeKind::UnableToDecrypt(_) => "This message cannot be read yet".into(),
            MsgLikeKind::LiveLocation(_) => "Live location".into(),
            MsgLikeKind::Other(_) => "Something this app cannot show".into(),
        },
        TimelineItemContent::MembershipChange(change) => {
            let whom = change
                .display_name()
                .unwrap_or_else(|| change.user_id().localpart().to_owned());
            match change.change() {
                Some(MembershipChange::Joined | MembershipChange::InvitationAccepted) => {
                    format!("{whom} joined")
                }
                Some(MembershipChange::Left) => format!("{whom} left"),
                Some(MembershipChange::Invited) => format!("{who} invited {whom}"),
                Some(MembershipChange::InvitationRejected) => {
                    format!("{whom} declined the invitation")
                }
                Some(MembershipChange::InvitationRevoked) => {
                    format!("{who} took back the invitation of {whom}")
                }
                Some(MembershipChange::Kicked) => format!("{who} removed {whom}"),
                Some(MembershipChange::Banned | MembershipChange::KickedAndBanned) => {
                    format!("{who} banned {whom}")
                }
                Some(MembershipChange::Unbanned) => format!("{who} lifted the ban of {whom}"),
                Some(MembershipChange::Knocked) => format!("{whom} asks to join"),
                _ => format!("The membership of {whom} changed"),
            }
        }
        TimelineItemContent::ProfileChange(change) => match change.displayname_change() {
            Some(name) => match &name.new {
                Some(new) => format!("{who} is now called {new}"),
                None => format!("{who} removed their name"),
            },
            None => format!("{who} has a new picture"),
        },
        TimelineItemContent::OtherState(state) => match state.content() {
            State::RoomCreate(_) => format!("{who} created the room"),
            State::RoomEncryption(_) => "Messages are encrypted from here on".into(),
            State::RoomName(_) => format!("{who} renamed the room"),
            State::RoomTopic(_) => format!("{who} changed the topic"),
            State::RoomAvatar(_) => format!("{who} changed the picture of the room"),
            State::RoomPinnedEvents(_) => format!("{who} changed the pinned messages"),
            State::RoomTombstone(_) => "This room has moved".into(),
            _ => format!("{who} changed the settings of the room"),
        },
        TimelineItemContent::CallInvite | TimelineItemContent::RtcNotification { .. } => {
            format!("{who} started a call")
        }
        TimelineItemContent::FailedToParseMessageLike { .. }
        | TimelineItemContent::FailedToParseState { .. } => "Something this app cannot show".into(),
    }
}

/// The time for today, the day for everything older.
pub fn when(moment: MilliSecondsSinceUnixEpoch) -> String {
    let day = Date::at(milliseconds(moment));
    if day == Date::today() {
        time(moment)
    } else {
        format::date_as(day, DateStyle::DayMonth)
    }
}

pub fn time(moment: MilliSecondsSinceUnixEpoch) -> String {
    format::time(Time::at(milliseconds(moment)))
}

pub fn milliseconds(moment: MilliSecondsSinceUnixEpoch) -> f64 {
    u64::from(moment.get()) as f64
}
