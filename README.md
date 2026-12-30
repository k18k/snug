<p align="center"><img src="assets/icon.png" width="128" alt="The Snug icon: a speech bubble with a keyhole"></p>

# Snug

A Matrix client for iOS and Android, written in Rust.

Snug is built with [Uxide](https://github.com/k18k/uxide) (one Rust codebase, native views) and
[matrix-rust-sdk](https://github.com/matrix-org/matrix-rust-sdk).

**Status: just started.** Nothing works yet.

## Run it

You need Rust, the `uxide` command (`cargo install uxide-cli`), Xcode or Android Studio, and
Docker for the test server.

```sh
# 1. A Matrix homeserver on this computer, with three test accounts
cd dev/homeserver && docker compose up -d && ./seed.sh && cd ../..

# 2. The app
uxide run ios --hot
source dev/android-env.sh && uxide run android --hot
```

`cargo test` runs the tests.

## What is where

| Path | What |
|---|---|
| `src/lib.rs` | The app: its screens |
| `uxide.toml` | The app's name, id, version and icon |
| `brand/` | Name, icon, colours and store texts |
| `dev/homeserver/` | The test server ([tuwunel](https://github.com/matrix-construct/tuwunel)) and its accounts |

## Licence

MIT or Apache-2.0, at your option. See `LICENSE-MIT` and `LICENSE-APACHE`.

Snug is an independent project. It is compatible with the Matrix protocol and is not affiliated
with or endorsed by The Matrix.org Foundation. Matrix is a trademark of The Matrix.org Foundation.
