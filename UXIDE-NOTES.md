# Notes for Uxide

What Snug had to work around in Uxide 0.9, for fixing it upstream.

- [#202](https://github.com/k18k/uxide/issues/202) **`sign_in` can only make its own OAuth request.** A crate that builds the address itself
  (matrix-sdk with PKCE and state, or Matrix SSO, which brings back a `loginToken` and no `code`)
  needs "open this address, give me the address it came back with". Snug uses `open_url` and a
  route instead, so on iOS the user leaves the app for Safari and is asked before coming back.
- [#201](https://github.com/k18k/uxide/issues/201) **`open_link` wants `://`.** A redirect by RFC 8252, `com.example.app:/path`, opens no route.
  Matrix Authentication Service refuses a host in it, so Snug uses `com.example.app:///path`.
- [#204](https://github.com/k18k/uxide/issues/204) **Tasks that still run when a test thread ends** abort the process: what they hold (signals, a
  client of matrix-sdk) is dropped with the thread-local that has the tasks, when others are gone
  already. Snug runs its tests on threads that never end.
- [#203](https://github.com/k18k/uxide/issues/203) **`Runtime::enter` is not around drops.** What a screen held is dropped outside the runtime, and
  a client of matrix-sdk panics there without tokio. Snug enters tokio once in `main` for good.
- [#197](https://github.com/k18k/uxide/issues/197) **A `corner_radius` over half the height bends the shape on iOS**.
  `ios.rs` gives the number to `CALayer.cornerRadius` as it is, and UIKit does not limit it; Android
  and browsers do. `min(radius, width / 2, height / 2)` at layout would make them equal. Snug gives
  its pills a fixed height and half of it as the radius.
- [#198](https://github.com/k18k/uxide/issues/198) **A row of a `List` can keep old content on iOS** when one signal changes both the items and the
  `count`. `count` calls `reloadData` in the middle of the update; that sets the index of a reused
  row, which starts an update inside the update, and an effect of another row that was still
  waiting is lost. Seen in a chat that loaded older messages: a message was there twice and its
  neighbour not at all, in about four of five runs. Snug changes the count in a signal of its own
  after the items (src/rows.rs). Calling `reloadData` after the update would solve it for all.
- [#199](https://github.com/k18k/uxide/issues/199) **A `multiline` field is three lines high at least on iOS**, also when it is `bare`; Android gives
  one line there. A chat wants one that grows up to a limit and then scrolls. Snug estimates the
  lines and sets the `height` (`field_height` in src/composer.rs).
- [#200](https://github.com/k18k/uxide/issues/200) **`dismiss(); push(…)` loses the screen on Android.** `Dialog.dismiss` tells its listener later, so
  `activeStack` is still the stack of the sheet, and the pushed screen goes away with it. On iOS it
  works. Snug starts new chats on a pushed screen for that reason, not in a sheet.
- [#196](https://github.com/k18k/uxide/issues/196) **Android needs `CC_…` and `AR_…`** for crates with C code; Uxide sets only the linker. See
  dev/android-env.sh.
- **`data_dir()` works on the main thread only.**
- [#205](https://github.com/k18k/uxide/issues/205) **A button can be pressed again while its handler still runs.** Two taps made two rooms. Snug
  has `action::run` for that.
- [#206](https://github.com/k18k/uxide/issues/206) **Release builds are not made for size**, and an APK always has three processors. Snug sets
  `[profile.release]` in Cargo.toml and strips the app for iOS in uxide.toml.
- [#207](https://github.com/k18k/uxide/issues/207) **`target` grows to more than 100 GB**: every platform, processor and variant has its own copies, and
  Cargo deletes nothing. Snug keeps little debug information in `[profile.dev]`; when the disk is full, delete
  `target/uxide/hot-build` and the folders of platforms that you do not use, or run `cargo clean`.
- **A `WebView` cannot run a script before the page begins**, only when it is complete. Snug tries every 50 ms
  until the bridge to Element Call is in (src/call.rs).
