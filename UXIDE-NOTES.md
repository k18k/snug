# Notes for Uxide

What Snug had to work around in Uxide 0.9, for fixing it upstream.

- **`sign_in` can only make its own OAuth request.** A crate that builds the address itself
  (matrix-sdk with PKCE and state, or Matrix SSO, which brings back a `loginToken` and no `code`)
  needs "open this address, give me the address it came back with". Snug uses `open_url` and a
  route instead, so on iOS the user leaves the app for Safari and is asked before coming back.
- **`open_link` wants `://`.** A redirect by RFC 8252, `com.example.app:/path`, opens no route.
  Matrix Authentication Service refuses a host in it, so Snug uses `com.example.app:///path`.
- **Tasks that still run when a test thread ends** abort the process: what they hold (signals, a
  client of matrix-sdk) is dropped with the thread-local that has the tasks, when others are gone
  already. Snug runs its tests on threads that never end.
- **`Runtime::enter` is not around drops.** What a screen held is dropped outside the runtime, and
  a client of matrix-sdk panics there without tokio. Snug enters tokio once in `main` for good.
- **A `corner_radius` over half the height bends the shape on iOS** (the badge of LPG Tracker too).
  `ios.rs` gives the number to `CALayer.cornerRadius` as it is, and UIKit does not limit it; Android
  and browsers do. `min(radius, width / 2, height / 2)` at layout would make them equal. Snug gives
  its pills a fixed height and half of it as the radius.
- **A row of a `List` can keep old content on iOS** when one signal changes both the items and the
  `count`. `count` calls `reloadData` in the middle of the update; that sets the index of a reused
  row, which starts an update inside the update, and an effect of another row that was still
  waiting is lost. Seen in a chat that loaded older messages: a message was there twice and its
  neighbour not at all, in about four of five runs. Snug changes the count in a signal of its own
  after the items (src/rows.rs). Calling `reloadData` after the update would solve it for all.
- **A `multiline` field is three lines high at least on iOS**, also when it is `bare`; Android gives
  one line there. A chat wants one that grows up to a limit and then scrolls. Snug estimates the
  lines and sets the `height` (`field_height` in src/composer.rs).
- **`dismiss(); push(…)` loses the screen on Android.** `Dialog.dismiss` tells its listener later, so
  `activeStack` is still the stack of the sheet, and the pushed screen goes away with it. On iOS it
  works. Snug starts new chats on a pushed screen for that reason, not in a sheet.
- **Android needs `CC_…` and `AR_…`** for crates with C code; Uxide sets only the linker. See
  dev/android-env.sh.
- **`data_dir()` works on the main thread only.**
