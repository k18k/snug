# Notes for Uxide

What Snug has to work around in Uxide 0.10.1, for fixing it upstream.

- **`data_dir()` works on the main thread only.**
- **A `WebView` cannot run a script before the page begins**, only when it is complete. Snug tries every 50 ms
  until the bridge to Element Call is in (src/call.rs).

- **https on Android** (0.10.1): `reqwest` 0.13 asks the system about certificates through
  `rustls-platform-verifier`, which needs a start from Java. Without it the first https address panics
  ("Expect rustls-platform-verifier to be initialized"). Tests with `http://localhost` do not show it.
  Snug brings its own list of authorities (`webpki-root-certs`, `authorities` in src/account.rs).
