# Roadmap

Milestones in the order they are built. One is done when it builds for iOS and Android, runs on
the simulator and the emulator against the test server, its headless tests pass, and its code has
been simplified. "Verified" below says what was really tried, and where.

| | Milestone | State |
|---|---|---|
| 1 | Accounts: discovery, OAuth, SSO, password, registration, sessions in secure storage, switching, sign-out | done |
| 2 | Room list: previews, unread counts, invites, direct chats, search | done |
| 3 | Timeline and composer: text, replies, edits, reactions, redactions, receipts, typing | done |
| 4 | Images and files | done |
| 5 | Rooms: create, join, details, members, invite, leave | done |
| 6 | Encryption: device verification, cross-signing, key backup, recovery | done |
| 7 | Notifications | in progress |
| 8 | Voice and video calls | planned |

## What was verified

**1. Accounts.** iOS simulator and Android emulator: finding a server, password, room list, the
accounts sheet, and that the session is still there after the app was restarted. Without a device,
against the real test servers: OAuth and SSO through their web pages to the end, a refused sign-in,
registration with a token, a wrong password, a server that is none, two accounts and signing out.
Not tried: OAuth and SSO by hand in the browser of a phone (only that the link comes back to the
app on iOS), and registration steps that open in the browser (captcha, terms, email).

**2 to 5. Rooms and conversations.** On the simulator and the emulator: the list, a conversation with
a reply, a reaction and a picture, writing and sending, the menu of a message, making a room,
finding people, inviting and leaving. Without a device, against the test server and with a second
person on plain matrix-sdk: an invitation to an encrypted chat, messages both ways (checked to be
encrypted), reaction, reply, edit, deletion, sending a picture, joining a public room.
Not tried: choosing a photo or a file by hand on a device, very long rooms, and sending without a
connection. Typing notices and "read" are shown, but no test looks at them.

**6. Encryption.** Without a device: a recovery key made on a new account, the key opening an old
message on a second device, two devices comparing emojis, and new identity keys with the password.
The screens for the recovery key were seen on both phones; the emojis were not seen on a device yet.
Not tried: comparing with another person, confirming with another app, new keys on a server with OAuth.

**Known gaps.** Threads are shown as plain replies. Formatted text (bold, lists, links) is shown as
the plain text that every message carries too. Videos and sounds are named, not played. Spaces are
left out of the list. When the server ends a session, the account and its keys are removed here.

## Decisions

- **matrix-sdk-ui does the work.** `SyncService` syncs, `RoomListService` sorts and filters the
  rooms, `Timeline` builds the messages. The screens read the types of the SDK directly; there are
  no copies of them in Snug.
- **Newest first, by what the server says.** Sign-in: OAuth, then SSO, then password. Sync:
  sliding sync, then classic sync.
- **The browser of the system signs in**, and comes back over the link
  `io.github.k18k.snug:///signed-in`.
