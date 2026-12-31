//! The sound, the picture and the encryption of a call: MatrixRTC over LiveKit. Only this file knows the
//! engine of Element in calls/.

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
    time::Duration,
};

use futures_util::StreamExt;
use livekit::PlatformAudio;
use matrix_rtc_call::{CallKind, CallStatus, RingConfig};
use matrix_rtc_call_sdk::{
    Participant,
    livekit::{LiveKitCall, LiveKitCallOptions},
};
use matrix_rtc_core::{EncryptionConfig, LiveKitTransport, compat::MembershipFormat};
use matrix_rtc_transport::{
    I420Buffer, LocalTrackHandle, MediaConstraints, MediaStreamKind, PublishOptions,
    VideoFrame as SentFrame, VideoRotation, VideoSourceConfig,
};
use matrix_sdk::Room;
use tokio::{sync::watch, task::AbortHandle};
use uxide::{
    call_sound::CallSound,
    video::{CameraVideo, VideoFeed, VideoFrame},
};

use crate::{call::Kind, error::Error, rooms};

pub struct Live {
    call: LiveKitCall,
    /// The microphone and the loudspeaker are open as long as these are there.
    _device: Option<PlatformAudio>,
    sound: CallSound,
    /// The picture of the user, once it was sent. Without a camera the others see that it is off.
    picture: Option<Arc<dyn LocalTrackHandle>>,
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
    /// Goes into the call of a room. The first one there rings at the other in a direct chat.
    pub async fn join(room: &Room, kind: Kind) -> Result<Self, Error> {
        let intent = match kind {
            Kind::Voice => "audio",
            Kind::Video => "video",
        };
        let running = room.has_active_room_call();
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
        let transport = transport(room).await?;
        let sound = CallSound::start(&rooms::name(room)).await?;
        #[cfg(target_os = "android")]
        prepare_android();
        // Tests are silent, and hear nothing of the room that they run in.
        let device = (!cfg!(test)).then(PlatformAudio::new).transpose()?;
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
        let call = LiveKitCall::join(room, options).await?;
        call.publish(PublishOptions {
            // The microphone of the phone.
            audio: None,
            ..PublishOptions::microphone()
        })
        .await?;
        Ok(Self {
            call,
            _device: device,
            sound,
            picture: None,
            camera: None,
            shown: HashMap::new(),
        })
    }

    pub fn status(&self) -> watch::Receiver<CallStatus> {
        self.call.subscribe_status()
    }

    pub fn people(&self) -> watch::Receiver<Vec<Participant>> {
        self.call.subscribe_participants()
    }

    pub async fn mute(&self, muted: bool) -> Result<(), Error> {
        let kind = MediaStreamKind::Microphone;
        self.call.engine().set_local_muted(kind, muted).await?;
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
        let track = Arc::new(OnceLock::<Arc<dyn LocalTrackHandle>>::new());
        let taken = track.clone();
        let camera = CameraVideo::start(front, move |frame| {
            if let Some(track) = taken.get() {
                // After the call nobody takes it, and the camera stops.
                let _ = track.capture_video(sent(frame));
            }
        });
        let camera = match camera.await {
            Ok(camera) => camera,
            Err(reason) => {
                self.stop_filming().await?;
                return Err(reason.into());
            }
        };
        if let Some(picture) = &self.picture {
            let _ = track.set(picture.clone());
            let kind = MediaStreamKind::Camera;
            self.call.engine().set_local_muted(kind, false).await?;
        } else {
            let size = VideoSourceConfig {
                width: 1280,
                height: 720,
            };
            let picture = self.call.publish(PublishOptions::camera(size)).await?;
            let _ = track.set(picture.clone());
            self.picture = Some(picture);
        }
        let feed = camera.feed();
        self.camera = Some(camera);
        Ok(feed)
    }

    pub async fn stop_filming(&mut self) -> Result<(), Error> {
        self.camera = None;
        if self.picture.is_some() {
            let kind = MediaStreamKind::Camera;
            self.call.engine().set_local_muted(kind, true).await?;
        }
        Ok(())
    }

    /// What the others show now, screens first. Ask again when `people` changes, and after `LATER`: the first frames
    /// come a moment after the news of them.
    pub fn pictures(&mut self) -> Vec<Picture> {
        let mut pictures = Vec::new();
        let mut shown = HashMap::new();
        for person in self.call.participants() {
            for stream in &person.streams {
                if person.is_local || stream.muted || !stream.kind.is_video() {
                    continue;
                }
                let key = (person.member_id.clone(), stream.kind);
                let old = self
                    .shown
                    .remove(&key)
                    .filter(|old| !old.work.is_finished());
                let Some(new) = old.or_else(|| self.watch(&key)) else {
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

    fn watch(&self, (member, kind): &(String, MediaStreamKind)) -> Option<Shown> {
        let mut frames = self.call.remote_track(member, *kind)?.video_frames()?;
        // Nothing comes before somebody says that they look.
        let looks = MediaConstraints::default();
        self.call.set_constraints(member, *kind, looks);
        let feed = VideoFeed::new();
        let work = tokio::spawn({
            let feed = feed.clone();
            async move {
                while let Some(frame) = frames.next().await {
                    feed.show(received(frame));
                }
            }
        });
        Some(Shown {
            feed,
            work: work.abort_handle(),
        })
    }

    pub async fn leave(self) -> Result<(), Error> {
        Ok(self.call.leave().await?)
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

/// Where calls of this server run. It may say so in the old way or in the new one, and the call works with both.
async fn transport(room: &Room) -> Result<LiveKitTransport, Error> {
    let offered = room.client().discover_rtc_transports().await?;
    let offered = offered.unwrap_or_default();
    let of = |wanted: &str| {
        offered
            .iter()
            .filter(|transport| transport.transport_type() == wanted)
            .filter_map(|transport| serde_json::to_value(transport).ok())
            .find_map(|transport| serde_json::from_value(transport).ok())
    };
    of("livekit")
        .or_else(|| of("m.livekit"))
        .ok_or_else(|| "The server of your account has no place for calls.".into())
}
