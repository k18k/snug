//! The sound, the picture and the encryption of a call: MatrixRTC over LiveKit, or from phone to phone as older
//! clients do it, see classic.rs. Only this file knows the engine of Element in calls/.

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
    time::Duration,
};

use futures_util::{Stream, StreamExt};
use livekit::{
    PlatformAudio,
    webrtc::{
        video_frame::{
            BoxVideoFrame, I420Buffer as OldBuffer, VideoBuffer, VideoFrame as OldFrame,
            VideoRotation as OldRotation,
        },
        video_source::native::NativeVideoSource,
        video_stream::native::NativeVideoStream,
    },
};
use matrix_rtc_call::{CallEnd, CallKind, CallStatus, RingConfig};
use matrix_rtc_call_sdk::{
    Participant,
    livekit::{LiveKitCall, LiveKitCallOptions},
};
use matrix_rtc_core::{EncryptionConfig, LiveKitTransport, compat::MembershipFormat};
use matrix_rtc_transport::{
    I420Buffer, LocalTrackHandle, MediaConstraints, MediaStreamKind, PublishOptions,
    VideoFrame as SentFrame, VideoRotation, VideoSourceConfig,
};
use matrix_sdk::{Room, ruma::events::StateEventType};
use tokio::{sync::watch, task::AbortHandle};
use uxide::{
    call_sound::CallSound,
    video::{CameraVideo, VideoFeed, VideoFrame},
};

use crate::{
    call::Kind,
    classic::{self, Invitation, Talk},
    error::Error,
    rooms,
};

/// Where a call is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Connecting,
    /// It rings at the other side.
    Calling,
    /// Since this time, in milliseconds.
    Talking {
        since: u64,
        is_weak: bool,
    },
    Over(&'static str),
}

enum Line {
    New {
        call: LiveKitCall,
        status: watch::Receiver<CallStatus>,
        people: watch::Receiver<Vec<Participant>>,
    },
    Old(Talk),
}

/// Where the pictures of the camera go.
#[derive(Clone)]
enum Sink {
    New(Arc<dyn LocalTrackHandle>),
    Old(NativeVideoSource),
}

impl Sink {
    fn take(&self, frame: &VideoFrame) {
        // After the call nobody takes it, and the camera stops.
        match self {
            Self::New(track) => {
                let _ = track.capture_video(sent(frame));
            }
            Self::Old(source) => {
                source.capture_frame(&for_old(frame));
            }
        }
    }
}

pub struct Live {
    line: Line,
    /// The microphone and the loudspeaker are open as long as these are there.
    _device: Option<PlatformAudio>,
    sound: CallSound,
    /// The picture of the user, once it was sent. Without a camera the others see that it is off.
    picture: Option<Sink>,
    camera: Option<CameraVideo>,
    /// Those of the others, by who it is and which.
    shown: HashMap<(String, MediaStreamKind), Shown>,
}

/// A picture of somebody else on its way to the screen.
struct Shown {
    feed: VideoFeed,
    work: AbortHandle,
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.work.abort();
    }
}

/// A picture to put on the screen.
#[derive(Clone, PartialEq)]
pub struct Picture {
    pub user: String,
    pub feed: VideoFeed,
    /// A screen has to be seen as a whole, a face not.
    pub is_screen: bool,
}

impl Live {
    /// Goes into the call of a room. The first one there rings at the other in a direct chat. Whoever calls in the
    /// old way has sent an `invitation`.
    pub async fn join(
        room: &Room,
        kind: Kind,
        invitation: Option<Invitation>,
    ) -> Result<Self, Error> {
        let transport = if invitation.is_some() {
            None
        } else {
            transport(room).await?
        };
        let Some(transport) = transport else {
            if invitation.is_none() && !classic::is_for_two(room) {
                return Err(
                    "The server of your account has no place for calls of more than two.".into(),
                );
            }
            let (sound, device) = open_sound(room).await?;
            let talk = Talk::start(room, invitation, kind == Kind::Video).await?;
            return Ok(Self::new(Line::Old(talk), device, sound));
        };
        let intent = match kind {
            Kind::Voice => "audio",
            Kind::Video => "video",
        };
        let running = is_there(room);
        let kind = if room.is_direct().await? {
            CallKind::Direct {
                ring: (!running).then(|| RingConfig {
                    intent: Some(intent.into()),
                    ..Default::default()
                }),
            }
        } else {
            CallKind::Group {
                notify: (!running).then(|| matrix_rtc_call::GroupNotify {
                    intent: Some(intent.into()),
                    ..Default::default()
                }),
            }
        };
        let (sound, device) = open_sound(room).await?;
        let options = LiveKitCallOptions {
            kind,
            // What Element X and Element Web speak today.
            format: MembershipFormat::RoomState,
            livekit_transport: Some(transport),
            // As Element Call: somebody who has not confirmed their device can be heard too.
            encryption_config: Some(EncryptionConfig {
                require_confirmed_sender: false,
                ..Default::default()
            }),
            ..Default::default()
        };
        let call = LiveKitCall::join(room, options).await;
        let call = call.map_err(|error| -> Error {
            // The others have left while this phone was on its way.
            if error.to_string().contains("is over") {
                "Nobody is there any more.".into()
            } else {
                error.into()
            }
        })?;
        call.publish(PublishOptions {
            // The microphone of the phone.
            audio: None,
            ..PublishOptions::microphone()
        })
        .await?;
        let line = Line::New {
            status: call.subscribe_status(),
            people: call.subscribe_participants(),
            call,
        };
        Ok(Self::new(line, device, sound))
    }

    fn new(line: Line, device: Option<PlatformAudio>, sound: CallSound) -> Self {
        Self {
            line,
            _device: device,
            sound,
            picture: None,
            camera: None,
            shown: HashMap::new(),
        }
    }

    pub fn state(&mut self) -> State {
        match &mut self.line {
            Line::New { status, .. } => match &*status.borrow_and_update() {
                CallStatus::Connecting => State::Connecting,
                CallStatus::Calling { .. } => State::Calling,
                CallStatus::Connected { since_ms, degraded } => State::Talking {
                    since: *since_ms,
                    is_weak: *degraded,
                },
                CallStatus::Ended { reason } => State::Over(words(reason)),
            },
            Line::Old(talk) => *talk.state.borrow_and_update(),
        }
    }

    /// Waits until there is something new about the state or the pictures. `false` if nothing comes any more.
    pub async fn changed(&mut self) -> bool {
        match &mut self.line {
            Line::New { status, people, .. } => tokio::select! {
                changed = status.changed() => changed.is_ok(),
                _ = people.changed() => true,
            },
            Line::Old(talk) => talk.state.changed().await.is_ok(),
        }
    }

    pub async fn mute(&self, muted: bool) -> Result<(), Error> {
        match &self.line {
            Line::New { call, .. } => {
                let kind = MediaStreamKind::Microphone;
                call.engine().set_local_muted(kind, muted).await?;
            }
            Line::Old(talk) => talk.mute(muted),
        }
        Ok(())
    }

    /// Lets the whole room hear the call, or only the ear.
    pub fn speaker(&self, on: bool) {
        self.sound.speaker(on);
    }

    /// Sends the picture of a camera, and gives what the user sees of themselves.
    pub async fn film(&mut self, front: bool) -> Result<VideoFeed, Error> {
        // The one that runs gives the camera back first.
        self.camera = None;
        // The others hear of a picture only when there is one.
        let track = Arc::new(OnceLock::<Sink>::new());
        let taken = track.clone();
        let camera = CameraVideo::start(front, move |frame| {
            if let Some(track) = taken.get() {
                track.take(frame);
            }
        });
        let camera = match camera.await {
            Ok(camera) => camera,
            Err(reason) => {
                self.stop_filming().await?;
                return Err(reason.into());
            }
        };
        let picture = match (&mut self.line, &self.picture) {
            (Line::Old(talk), _) => Sink::Old(talk.film()?),
            (Line::New { call, .. }, Some(picture)) => {
                let kind = MediaStreamKind::Camera;
                call.engine().set_local_muted(kind, false).await?;
                picture.clone()
            }
            (Line::New { call, .. }, None) => {
                let size = VideoSourceConfig {
                    width: 1280,
                    height: 720,
                };
                Sink::New(call.publish(PublishOptions::camera(size)).await?)
            }
        };
        let _ = track.set(picture.clone());
        self.picture = Some(picture);
        let feed = camera.feed();
        self.camera = Some(camera);
        Ok(feed)
    }

    pub async fn stop_filming(&mut self) -> Result<(), Error> {
        self.camera = None;
        match &self.line {
            Line::New { call, .. } if self.picture.is_some() => {
                let kind = MediaStreamKind::Camera;
                call.engine().set_local_muted(kind, true).await?;
            }
            Line::New { .. } => {}
            Line::Old(talk) => {
                talk.stop_filming();
                if let Some(picture) = &self.picture {
                    picture.take(&black());
                }
            }
        }
        Ok(())
    }

    /// What the others show now, screens first. Ask again after `changed`, and after `LATER`: the first frames
    /// come a moment after the news of them.
    pub fn pictures(&mut self) -> Vec<Picture> {
        let call = match &self.line {
            Line::New { call, .. } => call,
            Line::Old(talk) => {
                let user = talk.with.to_string();
                let Some(track) = talk.seen() else {
                    return Vec::new();
                };
                let key = (user.clone(), MediaStreamKind::Camera);
                let shown = self.shown.entry(key).or_insert_with(|| {
                    let frames = NativeVideoStream::new(track);
                    show(frames.map(|frame| from_old(&frame)))
                });
                return vec![Picture {
                    user,
                    feed: shown.feed.clone(),
                    is_screen: false,
                }];
            }
        };
        let mut pictures = Vec::new();
        let mut shown = HashMap::new();
        for person in call.participants() {
            for stream in &person.streams {
                if person.is_local || stream.muted || !stream.kind.is_video() {
                    continue;
                }
                let key = (person.member_id.clone(), stream.kind);
                let old = self
                    .shown
                    .remove(&key)
                    .filter(|old| !old.work.is_finished());
                let Some(new) = old.or_else(|| watch(call, &key)) else {
                    continue;
                };
                pictures.push(Picture {
                    user: person.user_id.clone(),
                    feed: new.feed.clone(),
                    is_screen: stream.kind == MediaStreamKind::ScreenShare,
                });
                shown.insert(key, new);
            }
        }
        self.shown = shown;
        pictures.sort_by_key(|picture| !picture.is_screen);
        pictures
    }

    pub async fn leave(self) -> Result<(), Error> {
        match self.line {
            Line::New { call, .. } => call.leave().await?,
            Line::Old(talk) => talk.hang_up().await,
        }
        Ok(())
    }
}

fn watch(call: &LiveKitCall, (member, kind): &(String, MediaStreamKind)) -> Option<Shown> {
    let frames = call.remote_track(member, *kind)?.video_frames()?;
    // Nothing comes before somebody says that they look.
    let looks = MediaConstraints::default();
    call.set_constraints(member, *kind, looks);
    Some(show(frames.map(received)))
}

/// Puts pictures onto the screen as they come.
fn show(mut frames: impl Stream<Item = VideoFrame> + Send + Unpin + 'static) -> Shown {
    let feed = VideoFeed::new();
    let work = tokio::spawn({
        let feed = feed.clone();
        async move {
            while let Some(frame) = frames.next().await {
                feed.show(frame);
            }
        }
    });
    Shown {
        feed,
        work: work.abort_handle(),
    }
}

/// The phone is in a call from now on, with its microphone and loudspeaker.
async fn open_sound(room: &Room) -> Result<(CallSound, Option<PlatformAudio>), Error> {
    let sound = CallSound::start(&rooms::name(room)).await?;
    #[cfg(target_os = "android")]
    prepare_android();
    // Tests are silent, and hear nothing of the room that they run in.
    let device = (!cfg!(test)).then(PlatformAudio::new).transpose()?;
    Ok((sound, device))
}

fn words(end: &CallEnd) -> &'static str {
    match end {
        CallEnd::Declined => "Declined",
        CallEnd::Unanswered => "No answer",
        CallEnd::RingNotSent => "The call did not go out",
        CallEnd::Empty => "Nobody is there any more",
        CallEnd::ConnectionClosed { .. } => "The connection was lost",
        CallEnd::Left | CallEnd::OthersLeft | CallEnd::SlotClosed => "The call has ended",
    }
}

/// How long to wait until the pictures of new people are there.
pub const LATER: Duration = Duration::from_millis(700);

fn sent(frame: &VideoFrame) -> SentFrame {
    let half = frame.width.div_ceil(2);
    SentFrame {
        buffer: I420Buffer {
            width: frame.width,
            height: frame.height,
            data_y: frame.y.clone(),
            stride_y: frame.width,
            data_u: frame.u.clone(),
            stride_u: half,
            data_v: frame.v.clone(),
            stride_v: half,
        },
        rotation: match frame.rotation {
            90 => VideoRotation::Deg90,
            180 => VideoRotation::Deg180,
            270 => VideoRotation::Deg270,
            _ => VideoRotation::Deg0,
        },
        timestamp_us: frame.microseconds,
    }
}

fn received(frame: SentFrame) -> VideoFrame {
    let I420Buffer {
        width,
        height,
        data_y,
        stride_y,
        data_u,
        stride_u,
        data_v,
        stride_v,
    } = frame.buffer;
    let (wide, high) = (width.div_ceil(2), height.div_ceil(2));
    VideoFrame {
        width,
        height,
        y: packed(data_y, stride_y, width, height),
        u: packed(data_u, stride_u, wide, high),
        v: packed(data_v, stride_v, wide, high),
        rotation: match frame.rotation {
            VideoRotation::Deg0 => 0,
            VideoRotation::Deg90 => 90,
            VideoRotation::Deg180 => 180,
            VideoRotation::Deg270 => 270,
        },
        microseconds: frame.timestamp_us,
    }
}

/// For a call from phone to phone.
fn for_old(frame: &VideoFrame) -> OldFrame<OldBuffer> {
    let mut buffer = OldBuffer::new(frame.width, frame.height);
    let rows = buffer.strides();
    let (y, u, v) = buffer.data_mut();
    let wide = frame.width.div_ceil(2);
    for (to, to_row, from, from_row) in [
        (y, rows.0, &frame.y, frame.width),
        (u, rows.1, &frame.u, wide),
        (v, rows.2, &frame.v, wide),
    ] {
        let from = from.chunks_exact(from_row.max(1) as usize);
        for (to, from) in to.chunks_mut(to_row.max(1) as usize).zip(from) {
            to[..from.len()].copy_from_slice(from);
        }
    }
    let rotation = match frame.rotation {
        90 => OldRotation::VideoRotation90,
        180 => OldRotation::VideoRotation180,
        270 => OldRotation::VideoRotation270,
        _ => OldRotation::VideoRotation0,
    };
    let mut made = OldFrame::new(rotation, buffer);
    made.timestamp_us = frame.microseconds;
    made
}

fn from_old(frame: &BoxVideoFrame) -> VideoFrame {
    let buffer = frame.buffer.to_i420();
    let (width, height) = (buffer.width(), buffer.height());
    let (rows, (y, u, v)) = (buffer.strides(), buffer.data());
    let (wide, high) = (width.div_ceil(2), height.div_ceil(2));
    VideoFrame {
        width,
        height,
        y: packed(y.to_vec(), rows.0, width, height),
        u: packed(u.to_vec(), rows.1, wide, high),
        v: packed(v.to_vec(), rows.2, wide, high),
        rotation: frame.rotation as u32,
        microseconds: frame.timestamp_us,
    }
}

/// What others see when the camera is off.
fn black() -> VideoFrame {
    let (width, height) = (320, 180);
    VideoFrame {
        width,
        height,
        y: vec![16; (width * height) as usize],
        u: vec![128; (width * height / 4) as usize],
        v: vec![128; (width * height / 4) as usize],
        rotation: 0,
        microseconds: 0,
    }
}

/// Without the gaps that WebRTC leaves between the rows.
fn packed(bytes: Vec<u8>, row: u32, wide: u32, high: u32) -> Vec<u8> {
    let (row, wide, high) = (row as usize, wide as usize, high as usize);
    if row == wide && bytes.len() == wide * high {
        return bytes;
    }
    let rows = bytes.chunks(row.max(1)).take(high);
    rows.flat_map(|row| &row[..wide.min(row.len())])
        .copied()
        .collect()
}

/// WebRTC opens the microphone and the codecs with Java. Only the first time does something.
#[cfg(target_os = "android")]
fn prepare_android() {
    let (vm, context) = uxide::android::java();
    // SAFETY: Uxide gives out the machine of this process, and a reference that is never freed.
    let (vm, context) = unsafe {
        let vm = jni::JavaVM::from_raw(vm.cast()).expect("the app runs in it");
        (vm, jni::objects::JObject::from_raw(context.cast()))
    };
    livekit::webrtc::android::initialize_android_context(&vm, &context);
}

/// Whether somebody else is in the call of this room. What an earlier call of this phone may have left there does
/// not count: it would ring nobody.
pub fn is_there(room: &Room) -> bool {
    let people = room.active_room_call_participants();
    people.iter().any(|user| user != room.own_user_id())
}

/// Where calls of this server run. It may say so in the old way or in the new one, and the call works with both.
/// `None` if it has no place for them, or the user may not use it in this room.
async fn transport(room: &Room) -> Result<Option<LiveKitTransport>, Error> {
    let levels = room.power_levels().await?;
    if !levels.user_can_send_state(room.own_user_id(), StateEventType::CallMember) {
        return Ok(None);
    }
    let offered = room.client().discover_rtc_transports().await?;
    let offered = offered.unwrap_or_default();
    let of = |wanted: &str| {
        offered
            .iter()
            .filter(|transport| transport.transport_type() == wanted)
            .filter_map(|transport| serde_json::to_value(transport).ok())
            .find_map(|transport| serde_json::from_value(transport).ok())
    };
    Ok(of("livekit").or_else(|| of("m.livekit")))
}
