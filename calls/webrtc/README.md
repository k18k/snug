The half of WebRTC in Java, for the microphone and the codecs of Android. It is `libwebrtc.jar` of
https://github.com/livekit/rust-sdks/releases/tag/webrtc-a6e4448, which webrtc-sys 0.4.2 downloads for its own half.
Both have to be of the same release: when `livekit` in Cargo.toml changes, take the new file from
`target/debug/build/scratch/*/out/livekit_webrtc/`.
