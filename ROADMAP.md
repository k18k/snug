# Roadmap

Milestones in the order they are built. One is done when it builds for iOS and Android, runs on
the simulator and the emulator against the test server, its headless tests pass, and its code has
been simplified. "Verified" below says what was really tried, and where.

| | Milestone | State |
|---|---|---|
| 1 | Accounts: discovery, OAuth, SSO, password, registration, sessions in secure storage, switching, sign-out | done |
| 2 | Room list: previews, unread counts, invites, direct chats, search | in progress |
| 3 | Timeline and composer: text, replies, edits, reactions, redactions, receipts, typing | planned |
| 4 | Images and files | planned |
| 5 | Rooms: create, join, details, members, invite, leave | planned |
| 6 | Encryption: device verification, cross-signing, key backup, recovery | planned |
| 7 | Notifications | planned |
| 8 | Voice and video calls | planned |

## What was verified

**1. Accounts.** iOS simulator and Android emulator: finding a server, password, room list, the
accounts sheet, and that the session is still there after the app was restarted. Without a device,
against the real test servers: OAuth and SSO through their web pages to the end, a refused sign-in,
registration with a token, a wrong password, a server that is none, two accounts and signing out.
Not tried: OAuth and SSO by hand in the browser of a phone (only that the link comes back to the
app on iOS), and registration steps that open in the browser (captcha, terms, email).

## Decisions

- **matrix-sdk-ui does the work.** `SyncService` syncs, `RoomListService` sorts and filters the
  rooms, `Timeline` builds the messages. The screens read the types of the SDK directly; there are
  no copies of them in Snug.
- **Newest first, by what the server says.** Sign-in: OAuth, then SSO, then password. Sync:
  sliding sync, then classic sync.
- **The browser of the system signs in**, and comes back over the link
  `io.github.k18k.snug:///signed-in`.
