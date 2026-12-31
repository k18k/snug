# What Snug has changed here

This is [matrix-rust-rtc](https://github.com/element-hq/matrix-rust-rtc) of Element Creations Ltd., version 0.6.1
(2ae5e32c52732264dcee942a521c9524cf5cf701), under the AGPL-3.0; see `LICENSE`. Changed on 2026-12-31:

- Only the six crates that Snug needs, without the ones for Swift, Kotlin and the web.
- `Cargo.toml`: the released matrix-sdk 0.21 and ruma 0.18 instead of revisions of their repositories.
- `matrix-rtc-matrix-sdk/src/rtc_requests.rs`: `HttpClient::raw()`, which that release needs.
- `matrix-rtc-matrix-sdk/src/sdk.rs`: the keys of a call go to all devices of the people in it, as messages in
  Snug do, and not only to confirmed ones.
- `matrix-rtc-livekit/src/net/`: on Android the bundled roots verify certificates, as for homeservers in Snug.
- `matrix-rtc-livekit/src/transport_impl.rs`: a microphone published without a format is the one of the phone.
