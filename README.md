<p align="center"><img src="assets/icon.png" width="128" alt="The Snug icon: a dot held in one slim line"></p>

# Snug

A Matrix client for iOS and Android, written in Rust.

Snug is built with [Uxide](https://github.com/k18k/uxide) (one Rust codebase, native views) and
[matrix-rust-sdk](https://github.com/matrix-org/matrix-rust-sdk).

**Status: in development.** [ROADMAP.md](ROADMAP.md) says what works.

## Run it

You need Rust, the `uxide` command (`cargo install uxide-cli`), Xcode or Android Studio, and
Docker for the test server.

```sh
# 1. Two Matrix homeservers on this computer, each with the same three test accounts:
#    http://localhost:8008 (password and SSO) and http://localhost:8009 (OAuth)
cd dev/homeserver && docker compose up -d && ./seed.sh && cd ../..

# 2. The app
uxide run ios --hot
source dev/android-env.sh && uxide run android --hot
```

Android needs two things more:

- `source dev/android-env.sh` once in every new terminal. Without it the build stops with
  `failed to find tool "aarch64-linux-android-clang"`.
- The servers under the same addresses as on this computer, once after every start of the emulator:

  ```sh
  adb reverse tcp:8008 tcp:8008 && adb reverse tcp:8009 tcp:8009
  ```

`cargo test` runs the tests without a device, and `uxide test ios android` walks through the app on
a simulator and an emulator. Both need the servers.

## What is where

| Path | What |
|---|---|
| `src/` | The app; `src/lib.rs` is its start |
| `uxide.toml` | The app's name, id, version and icon |
| `brand/` | Name, icon, colours and store texts |
| `dev/homeserver/` | The test servers ([tuwunel](https://github.com/matrix-construct/tuwunel)) and their accounts |

## Licence

MIT or Apache-2.0, at your option. See `LICENSE-MIT` and `LICENSE-APACHE`.

Snug is an independent project. It is compatible with the Matrix protocol and is not affiliated
with or endorsed by The Matrix.org Foundation. Matrix is a trademark of The Matrix.org Foundation.
