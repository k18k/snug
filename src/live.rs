//! The sound, the picture and the encryption of a call: MatrixRTC over LiveKit. Only this file knows the
//! engine of Element in calls/.

use livekit::PlatformAudio;
use matrix_rtc_call::{CallKind, CallStatus, RingConfig};
use matrix_rtc_call_sdk::{
    Participant,
    livekit::{LiveKitCall, LiveKitCallOptions},
};
use matrix_rtc_core::{EncryptionConfig, LiveKitTransport, compat::MembershipFormat};
use matrix_rtc_transport::{MediaStreamKind, PublishOptions};
use matrix_sdk::Room;
use tokio::sync::watch;
use uxide::call_sound::CallSound;

use crate::{call::Kind, error::Error, rooms};

pub struct Live {
    call: LiveKitCall,
    /// The microphone and the loudspeaker are open as long as these are there.
    _device: Option<PlatformAudio>,
    sound: CallSound,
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

    pub async fn leave(self) -> Result<(), Error> {
        Ok(self.call.leave().await?)
    }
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
