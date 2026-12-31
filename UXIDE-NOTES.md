# Notes for Uxide

What Snug has to work around in Uxide 0.10.1, for fixing it upstream.

- **`data_dir()` works on the main thread only.**
- **A `WebView` cannot run a script before the page begins**, only when it is complete. Snug tries every 50 ms
  until the bridge to Element Call is in (src/call.rs).
