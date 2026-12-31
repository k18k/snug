# The push gateway

A Matrix server cannot reach Apple and Google by itself. It tells this gateway that there is news, and
the gateway wakes the phone. It hears the ID of a message and of its room, never what it says.

You need a server with a public name, with ports 80 and 443 open, and Docker.

1. Copy this folder to the server.
2. Make a folder `secrets` in it, with two files:
   - `apns.p8`: the key for Apple Push Notifications. `key_id` and `team_id` in `sygnal.yaml` belong to it.
   - `firebase.json`: the key of a service account of the Firebase project `project_id`.
3. Start it: `PUSH_HOST=push.example.com docker compose up -d`
4. `curl https://push.example.com/health` answers without an error.
5. In `uxide.toml` of Snug: `push_gateway = "https://push.example.com/_matrix/push/v1/notify"`

**The keys never go into this repository, which is public.** `.gitignore` leaves out `secrets/` and the
names under which Apple and Google hand the files out.

For Android the app also needs the `google-services.json` of the Firebase project, beside `uxide.toml`:

```toml
[android]
google_services = "google-services.json"
```

A build with `--variant dev` has an id of its own, `io.github.k18k.snug.dev`. It needs an Android app with
that id in the same Firebase project; the file then has both.
