# Snug

An app for iOS, Android and the web, written in Rust with Uxide.

## Read first

Uxide is new, so do not write its API from memory. Before you change the UI, load the `uxide` skill. If it is not installed, read it here:
https://raw.githubusercontent.com/k18k/uxide/main/skills/uxide/SKILL.md

- Documentation: https://k18k.github.io/uxide/llms.txt lists the pages as Markdown, and https://k18k.github.io/uxide/llms-full.txt has all of them
- What is missing so far: https://github.com/k18k/uxide/blob/main/ROADMAP.md
- Complete apps: https://github.com/k18k/uxide/tree/main/examples
- The API of the version used here: `cargo doc -p uxide --no-deps`

## This project

- `src/lib.rs` is the app. `uxide.toml` holds its name, id, version and icon.
- The Xcode, Gradle and web projects are generated in `target/uxide/`. Do not edit them.
- `cargo test` runs the tests without a device. Add one for each screen. `uxide test web` runs them in a browser without a window.
- `uxide fmt` formats the code, also inside `ux!`.
- `uxide build web` checks that the app also compiles for a real platform.
- `uxide run web --watch` starts a server that keeps running, so start it in the background.
