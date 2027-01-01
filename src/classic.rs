//! Calls as older clients make them: for two, from phone to phone, with everything they agree on sent as messages
//! in the room (`m.call.*`, version 1 of the specification, and 0 when the other side speaks only that).
//! Used when the server has no place for the new ones, and to answer whoever calls this way.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use livekit::{
    rtc_engine::lk_runtime::LkRuntime,
    webrtc::{
        peer_connection::{OfferOptions, PeerConnection, PeerConnectionState, SignalingState},
        peer_connection_factory::{
            ContinualGatheringPolicy, IceServer, RtcConfiguration, native::PeerConnectionFactoryExt,
        },
        prelude::{
            AnswerOptions, IceCandidate, IceGatheringState, MediaStreamTrack, RtcAudioTrack,
            RtcVideoTrack, SdpType, SessionDescription, VideoResolution,
        },
        video_source::native::NativeVideoSource,
    },
};
use matrix_sdk::{
    Room,
    event_handler::EventHandlerDropGuard,
    room::MessagesOptions,
    ruma::{
        EventId, MilliSecondsSinceUnixEpoch, OwnedEventId, OwnedUserId, OwnedVoipId, UInt, VoipId,
        VoipVersionId,
        api::client::voip::get_turn_server_info,
        events::{
            AnySyncMessageLikeEvent as Event, AnySyncTimelineEvent, MessageLikeEventContent,
            call::{
                SessionDescription as Description,
                answer::CallAnswerEventContent,
                candidates::{CallCandidatesEventContent, Candidate},
                hangup::{CallHangupEventContent, Reason},
                invite::{CallInviteEventContent, OriginalSyncCallInviteEvent},
                negotiate::CallNegotiateEventContent,
                reject::CallRejectEventContent,
                select_answer::CallSelectAnswerEventContent,
            },
        },
        uint,
    },
};
use tokio::{
    sync::{
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
        watch,
    },
    task::JoinHandle,
};

use crate::{error::Error, live::State};

/// How long it rings at the other side, in milliseconds.
const RINGS: u32 = 60_000;
/// How long both may look for a way to each other, also when they lost it.
const SEARCH: Duration = Duration::from_secs(30);

/// Somebody calls.
#[derive(Clone)]
pub struct Invitation {
    pub event: OwnedEventId,
    call: OwnedVoipId,
    /// The device that calls. Only from version 1 on.
    party: Option<OwnedVoipId>,
    version: VoipVersionId,
    offer: String,
}

/// How many seconds somebody still waits for an answer, if they do.
pub fn seconds_left(event: &OriginalSyncCallInviteEvent) -> Option<u32> {
    let until = u64::from(event.origin_server_ts.get()) + u64::from(event.content.lifetime);
    let left = until.saturating_sub(MilliSecondsSinceUnixEpoch::now().get().into()) / 1000;
    (left > 0).then_some(left.min(120) as u32)
}

pub fn is_video(invite: &CallInviteEventContent) -> bool {
    invite.offer.sdp.contains("m=video")
}

/// Such a call is for two. In a larger room everybody would pick up.
pub fn is_for_two(room: &Room) -> bool {
    room.joined_members_count() == 2
}

/// Whoever calls in this room now, and has no answer yet.
pub async fn waiting(room: &Room) -> Result<Option<Invitation>, Error> {
    if !is_for_two(room) {
        return Ok(None);
    }
    let mut over = HashSet::new();
    for event in recent(room).await? {
        match event {
            Event::CallHangup(event) => {
                over.extend(event.as_original().map(|it| it.content.call_id.clone()))
            }
            Event::CallReject(event) => {
                over.extend(event.as_original().map(|it| it.content.call_id.clone()))
            }
            Event::CallAnswer(event) => {
                over.extend(event.as_original().map(|it| it.content.call_id.clone()))
            }
            Event::CallInvite(event) => {
                let Some(event) = event.as_original() else {
                    continue;
                };
                let invite = &event.content;
                let for_others = invite
                    .invitee
                    .as_ref()
                    .is_some_and(|who| who != room.own_user_id());
                if event.sender == room.own_user_id()
                    || for_others
                    || over.contains(&invite.call_id)
                    || seconds_left(event).is_none()
                {
                    continue;
                }
                return Ok(Some(Invitation {
                    event: event.event_id.clone(),
                    call: invite.call_id.clone(),
                    party: invite.party_id.clone(),
                    version: invite.version.clone(),
                    offer: invite.offer.sdp.clone(),
                }));
            }
            _ => {}
        }
    }
    Ok(None)
}

/// Whether this event calls in the old way.
pub async fn is_invitation(room: &Room, event: &EventId) -> bool {
    let event = room.event(event, None).await.ok();
    event.is_some_and(|event| {
        matches!(
            message(event.raw().deserialize()),
            Some(Event::CallInvite(_))
        )
    })
}

/// Says no, for all devices of the user.
pub async fn decline(room: &Room, invitation: Invitation) -> Result<(), Error> {
    let Invitation { call, version, .. } = invitation;
    if version == VoipVersionId::V0 {
        room.send(CallHangupEventContent::version_0(call)).await?;
    } else {
        room.send(CallRejectEventContent::version_1(call, VoipId::new()))
            .await?;
    }
    Ok(())
}

fn message<E>(event: Result<AnySyncTimelineEvent, E>) -> Option<Event> {
    match event.ok()? {
        AnySyncTimelineEvent::MessageLike(event) => Some(event),
        AnySyncTimelineEvent::State(_) => None,
    }
}

/// The last messages, the newest first. A sync may leave out some of those that come quickly.
async fn recent(room: &Room) -> Result<Vec<Event>, Error> {
    let mut options = MessagesOptions::backward();
    options.limit = uint!(40);
    let found = room.messages(options).await?.chunk;
    Ok(found
        .iter()
        .filter_map(|event| message(event.raw().deserialize()))
        .collect())
}

enum Heard {
    Message(Box<Event>),
    Way(IceCandidate),
    AllWays,
    Connection(PeerConnectionState),
    /// This phone sends something else from now on.
    Changed,
    Leave,
}

/// One call, for this phone.
pub struct Talk {
    peer: PeerConnection,
    microphone: RtcAudioTrack,
    camera: Option<(NativeVideoSource, RtcVideoTrack)>,
    /// What the other one shows.
    seen: Arc<Mutex<Option<RtcVideoTrack>>>,
    pub with: OwnedUserId,
    pub state: watch::Receiver<State>,
    heard: UnboundedSender<Heard>,
    work: JoinHandle<()>,
    factory: Arc<LkRuntime>,
}

impl Talk {
    /// Answers, or calls the other one in the room.
    pub async fn start(
        room: &Room,
        invitation: Option<Invitation>,
        video: bool,
    ) -> Result<Self, Error> {
        let others = room.joined_user_ids().await?;
        let with = others.into_iter().find(|user| user != room.own_user_id());
        let with = with.ok_or("Nobody else is here.")?;
        let factory = LkRuntime::instance();
        let mut settings = RtcConfiguration::default();
        settings.ice_servers = helpers(room).await;
        settings.continual_gathering_policy = ContinualGatheringPolicy::GatherOnce;
        let peer = factory.pc_factory().create_peer_connection(settings)?;
        let (sender, heard) = unbounded_channel();
        let seen = Arc::new(Mutex::new(None));
        let (said, state) = watch::channel(if invitation.is_some() {
            State::Connecting
        } else {
            State::Calling
        });
        listen(&peer, &sender, &seen, &said);
        let handler = room.add_event_handler({
            let sender = sender.clone();
            move |event: Event| {
                let _ = sender.send(Heard::Message(Box::new(event)));
                async {}
            }
        });
        let handler = room.client().event_handler_drop_guard(handler);

        if let Some(invitation) = &invitation {
            let offer = SessionDescription::parse(&invitation.offer, SdpType::Offer)?;
            peer.set_remote_description(offer).await?;
        }
        let microphone = factory.pc_factory().create_device_audio_track("microphone");
        peer.add_track(microphone.clone().into(), &["snug"])?;
        let mut talk = Self {
            peer: peer.clone(),
            microphone,
            camera: None,
            seen,
            with: with.clone(),
            state,
            heard: sender,
            work: tokio::spawn(async {}),
            factory,
        };
        if video {
            talk.add_camera()?;
        }
        let mut work = Work {
            room: room.clone(),
            peer,
            with,
            own: VoipId::new(),
            call: invitation
                .as_ref()
                .map_or_else(VoipId::new, |it| it.call.clone()),
            version: invitation
                .as_ref()
                .map_or(VoipVersionId::V1, |it| it.version.clone()),
            party: invitation.as_ref().map(|it| it.party.clone()),
            is_caller: invitation.is_none(),
            known: HashSet::new(),
            early: Vec::new(),
            found: Vec::new(),
            until: Some(Instant::now() + SEARCH),
            since: None,
            said,
            _handler: handler,
        };
        work.begin().await?;
        talk.work = tokio::spawn(work.run(heard));
        Ok(talk)
    }

    pub fn mute(&self, muted: bool) {
        self.microphone.set_enabled(!muted);
    }

    fn add_camera(&mut self) -> Result<NativeVideoSource, Error> {
        let size = VideoResolution {
            width: 1280,
            height: 720,
        };
        let source = NativeVideoSource::new(size, false);
        let track = self
            .factory
            .pc_factory()
            .create_video_track("camera", source.clone());
        self.peer.add_track(track.clone().into(), &["snug"])?;
        self.camera = Some((source.clone(), track));
        Ok(source)
    }

    /// Where the pictures of the camera go.
    pub fn film(&mut self) -> Result<NativeVideoSource, Error> {
        if let Some((source, track)) = &self.camera {
            track.set_enabled(true);
            return Ok(source.clone());
        }
        let source = self.add_camera()?;
        let _ = self.heard.send(Heard::Changed);
        Ok(source)
    }

    /// The others would go on to see the last picture, so the track sends black ones.
    pub fn stop_filming(&self) {
        if let Some((_, track)) = &self.camera {
            track.set_enabled(false);
        }
    }

    pub fn seen(&self) -> Option<RtcVideoTrack> {
        self.seen.lock().expect("nothing panics with it").clone()
    }

    pub async fn hang_up(self) {
        let _ = self.heard.send(Heard::Leave);
        let _ = self.work.await;
    }
}

/// The servers that help two phones find each other, or carry the call between them.
async fn helpers(room: &Room) -> Vec<IceServer> {
    let request = get_turn_server_info::v3::Request::new();
    // Without any, a call works in the same network, or when one of both is reachable.
    let Ok(found) = room.client().send(request).await else {
        return Vec::new();
    };
    if found.uris.is_empty() {
        return Vec::new();
    }
    vec![IceServer {
        urls: found.uris,
        username: found.username,
        password: found.password,
    }]
}

/// Passes on what WebRTC says on its own threads.
fn listen(
    peer: &PeerConnection,
    heard: &UnboundedSender<Heard>,
    seen: &Arc<Mutex<Option<RtcVideoTrack>>>,
    said: &watch::Sender<State>,
) {
    let sender = heard.clone();
    peer.on_ice_candidate(Some(Box::new(move |way| {
        let _ = sender.send(Heard::Way(way));
    })));
    let sender = heard.clone();
    peer.on_ice_gathering_state_change(Some(Box::new(move |state| {
        if state == IceGatheringState::Complete {
            let _ = sender.send(Heard::AllWays);
        }
    })));
    let sender = heard.clone();
    peer.on_connection_state_change(Some(Box::new(move |state| {
        let _ = sender.send(Heard::Connection(state));
    })));
    let (seen, said) = (seen.clone(), said.clone());
    peer.on_track(Some(Box::new(move |event| {
        if let MediaStreamTrack::Video(track) = event.track {
            *seen.lock().expect("nothing panics with it") = Some(track);
            // Whoever waits for news looks at the pictures again.
            said.send_modify(|_| {});
        }
    })));
}

/// What agrees on everything with the other side, until the end.
struct Work {
    room: Room,
    peer: PeerConnection,
    with: OwnedUserId,
    /// This device in this call.
    own: OwnedVoipId,
    call: OwnedVoipId,
    version: VoipVersionId,
    /// The device of the other one, once it is known: one of version 0 has no name.
    party: Option<Option<OwnedVoipId>>,
    is_caller: bool,
    known: HashSet<OwnedEventId>,
    /// Ways to devices that have not answered yet.
    early: Vec<(Option<OwnedVoipId>, Candidate)>,
    /// Ways to this phone that the other one does not know yet.
    found: Vec<Candidate>,
    /// When to give up.
    until: Option<Instant>,
    since: Option<u64>,
    said: watch::Sender<State>,
    _handler: EventHandlerDropGuard,
}

/// How a call ended.
enum End {
    /// Here, so the other side has to hear of it.
    Here(Reason, &'static str),
    There(&'static str),
}

const OVER: &str = "The call has ended";

impl Work {
    async fn send(&self, content: impl MessageLikeEventContent) -> Result<(), Error> {
        self.room.send(content).await?;
        Ok(())
    }

    async fn describe(&self, kind: SdpType, again: bool) -> Result<Description, Error> {
        let description = if kind == SdpType::Offer {
            // It takes whatever the other one sends.
            let options = OfferOptions {
                ice_restart: again,
                offer_to_receive_audio: None,
                offer_to_receive_video: None,
            };
            self.peer.create_offer(options).await?
        } else {
            self.peer.create_answer(AnswerOptions::default()).await?
        };
        self.peer.set_local_description(description.clone()).await?;
        Ok(Description::new(kind.to_string(), description.to_string()))
    }

    async fn begin(&mut self) -> Result<(), Error> {
        let (call, own) = (self.call.clone(), self.own.clone());
        if self.is_caller {
            let offer = self.describe(SdpType::Offer, false).await?;
            self.until = Some(Instant::now() + Duration::from_millis(RINGS.into()));
            return self
                .send(CallInviteEventContent::version_1(
                    call,
                    own,
                    RINGS.into(),
                    offer,
                ))
                .await;
        }
        let answer = self.describe(SdpType::Answer, false).await?;
        let mut content = CallAnswerEventContent::version_1(answer, call, own);
        if self.version == VoipVersionId::V0 {
            content.version = VoipVersionId::V0;
        }
        self.send(content).await
    }

    async fn run(mut self, mut heard: UnboundedReceiver<Heard>) {
        let mut soon = tokio::time::interval(Duration::from_millis(250));
        let mut look = tokio::time::interval(Duration::from_secs(2));
        let end = loop {
            let step = tokio::select! {
                Some(heard) = heard.recv() => self.hear(heard).await,
                _ = soon.tick() => self.tell_ways().await,
                _ = look.tick(), if self.since.is_none() => self.look().await,
            };
            match step {
                Ok(None) => {}
                Ok(Some(end)) => break end,
                // One message that got lost does not have to end the call: `until` does.
                Err(_) => {}
            }
            if self.until.is_some_and(|until| Instant::now() > until) {
                break if self.party.is_none() {
                    End::Here(Reason::InviteTimeout, "No answer")
                } else {
                    End::Here(Reason::IceTimeout, "The connection was lost")
                };
            }
        };
        self.peer.on_ice_candidate(None);
        self.peer.on_ice_gathering_state_change(None);
        self.peer.on_connection_state_change(None);
        self.peer.on_track(None);
        self.peer.close();
        let words = match end {
            End::There(words) => words,
            End::Here(reason, words) => {
                let mut content =
                    CallHangupEventContent::version_1(self.call.clone(), self.own.clone(), reason);
                content.version = self.version.clone();
                let _ = self.send(content).await;
                words
            }
        };
        self.said.send_replace(State::Over(words));
    }

    async fn hear(&mut self, heard: Heard) -> Result<Option<End>, Error> {
        match heard {
            Heard::Message(event) => return self.read(*event).await,
            Heard::Way(way) => self.found.push(Candidate::version_0(
                way.candidate(),
                way.sdp_mid(),
                UInt::try_from(way.sdp_mline_index()).unwrap_or_default(),
            )),
            // An empty one says that there are no more.
            Heard::AllWays => {
                self.found
                    .push(Candidate::version_0(String::new(), String::new(), uint!(0)))
            }
            Heard::Connection(PeerConnectionState::Connected) => {
                let now = || MilliSecondsSinceUnixEpoch::now().get().into();
                let since = *self.since.get_or_insert_with(now);
                self.until = None;
                self.said.send_replace(State::Talking {
                    since,
                    is_weak: false,
                });
            }
            Heard::Connection(PeerConnectionState::Disconnected | PeerConnectionState::Failed) => {
                if let Some(since) = self.since {
                    self.said.send_replace(State::Talking {
                        since,
                        is_weak: true,
                    });
                }
                self.until.get_or_insert_with(|| Instant::now() + SEARCH);
                // Only one of both looks again, or they would do it at once.
                if self.is_caller && self.since.is_some() {
                    self.negotiate(true).await?;
                }
            }
            Heard::Connection(_) => {}
            Heard::Changed => self.negotiate(false).await?,
            Heard::Leave => return Ok(Some(End::Here(Reason::UserHangup, OVER))),
        }
        Ok(None)
    }

    /// Offers something new in a call that runs. Version 0 does not know that.
    async fn negotiate(&mut self, again: bool) -> Result<(), Error> {
        if self.version == VoipVersionId::V0
            || self.peer.signaling_state() != SignalingState::Stable
        {
            return Ok(());
        }
        let offer = self.describe(SdpType::Offer, again).await?;
        self.send_negotiation(offer).await
    }

    async fn send_negotiation(&self, description: Description) -> Result<(), Error> {
        let (call, own) = (self.call.clone(), self.own.clone());
        self.send(CallNegotiateEventContent::version_1(
            call,
            own,
            RINGS.into(),
            description,
        ))
        .await
    }

    async fn tell_ways(&mut self) -> Result<Option<End>, Error> {
        if !self.found.is_empty() {
            let ways = std::mem::take(&mut self.found);
            let mut content =
                CallCandidatesEventContent::version_1(self.call.clone(), self.own.clone(), ways);
            content.version = self.version.clone();
            self.send(content).await?;
        }
        Ok(None)
    }

    async fn look(&mut self) -> Result<Option<End>, Error> {
        for event in recent(&self.room).await?.into_iter().rev() {
            if let Some(end) = self.read(event).await? {
                return Ok(Some(end));
            }
        }
        Ok(None)
    }

    async fn read(&mut self, event: Event) -> Result<Option<End>, Error> {
        if event.sender() != self.with && event.sender() != self.room.own_user_id() {
            return Ok(None);
        }
        let is_own = event.sender() != self.with;
        if !self.known.insert(event.event_id().to_owned()) {
            return Ok(None);
        }
        match event {
            Event::CallAnswer(event) => {
                let Some(event) = event
                    .as_original()
                    .filter(|it| it.content.call_id == self.call)
                else {
                    return Ok(None);
                };
                let answer = &event.content;
                if is_own {
                    let elsewhere = !self.is_caller && answer.party_id.as_ref() != Some(&self.own);
                    return Ok(elsewhere.then_some(End::There("Answered on another device")));
                }
                // The first one that picks up has the call.
                if !self.is_caller || self.party.is_some() {
                    return Ok(None);
                }
                let description = SessionDescription::parse(&answer.answer.sdp, SdpType::Answer)?;
                self.peer.set_remote_description(description).await?;
                self.party = Some(answer.party_id.clone());
                self.version = answer.version.clone();
                self.until = Some(Instant::now() + SEARCH);
                self.said.send_replace(State::Connecting);
                if let Some(party) = answer.party_id.clone() {
                    let (call, own) = (self.call.clone(), self.own.clone());
                    self.send(CallSelectAnswerEventContent::version_1(call, own, party))
                        .await?;
                }
                for (party, way) in std::mem::take(&mut self.early) {
                    if Some(&party) == self.party.as_ref() {
                        self.add(way).await?;
                    }
                }
            }
            Event::CallCandidates(event) if !is_own => {
                let Some(event) = event
                    .as_original()
                    .filter(|it| it.content.call_id == self.call)
                else {
                    return Ok(None);
                };
                for way in event.content.candidates.clone() {
                    match &self.party {
                        None => self.early.push((event.content.party_id.clone(), way)),
                        Some(party) if *party == event.content.party_id => self.add(way).await?,
                        Some(_) => {}
                    }
                }
            }
            Event::CallSelectAnswer(event) if !is_own => {
                let other = event.as_original().is_some_and(|it| {
                    it.content.call_id == self.call && it.content.selected_party_id != self.own
                });
                if other && !self.is_caller {
                    return Ok(Some(End::There("Answered on another device")));
                }
            }
            Event::CallNegotiate(event) if !is_own => {
                let Some(event) = event
                    .as_original()
                    .filter(|it| it.content.call_id == self.call)
                else {
                    return Ok(None);
                };
                let new = &event.content.description;
                let kind: SdpType = new.session_type.parse()?;
                // Both have offered at once: that of the caller counts.
                let clash = self.peer.signaling_state() != SignalingState::Stable;
                if kind == SdpType::Offer && clash && self.is_caller {
                    return Ok(None);
                }
                self.peer
                    .set_remote_description(SessionDescription::parse(&new.sdp, kind)?)
                    .await?;
                if kind == SdpType::Offer {
                    let answer = self.describe(SdpType::Answer, false).await?;
                    self.send_negotiation(answer).await?;
                }
            }
            Event::CallReject(event) => {
                let is_it = event
                    .as_original()
                    .is_some_and(|it| it.content.call_id == self.call);
                if is_it && self.is_caller && self.party.is_none() {
                    return Ok(Some(End::There("Declined")));
                }
            }
            Event::CallHangup(event) if !is_own => {
                let Some(event) = event
                    .as_original()
                    .filter(|it| it.content.call_id == self.call)
                else {
                    return Ok(None);
                };
                // In version 0 this also says no.
                let declined = self.is_caller && self.party.is_none();
                // Another device of theirs that has not got the call.
                if self
                    .party
                    .as_ref()
                    .is_some_and(|party| *party != event.content.party_id)
                {
                    return Ok(None);
                }
                return Ok(Some(End::There(if declined { "Declined" } else { OVER })));
            }
            _ => {}
        }
        Ok(None)
    }

    async fn add(&self, way: Candidate) -> Result<(), Error> {
        if way.candidate.is_empty() {
            return Ok(());
        }
        let line = way
            .sdp_m_line_index
            .map_or(0, |line| u64::from(line) as i32);
        let way = IceCandidate::parse(&way.sdp_mid.unwrap_or_default(), line, &way.candidate)?;
        // One that this phone cannot use says nothing about the others.
        let _ = self.peer.add_ice_candidate(way).await;
        Ok(())
    }
}
