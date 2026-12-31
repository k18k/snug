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
| 7 | Notifications while the app runs; push is prepared, but needs a gateway | done, without push |
| 8 | Voice and video calls | done, against local servers |
| 9 | Messages like Element Web | next |
| 10 | Rooms and spaces like Element Web | planned |
| 11 | Account and settings like Element Web | planned |

## What Element Web has and Snug does not yet

The aim is that nothing is missing, and several accounts on top.

- **Messages (9):** formatted text (bold, lists, quotes, code, links), mentions with suggestions, threads,
  polls, voice messages, playing videos and sounds, places, forwarding, any emoji as a reaction, the
  history of edits, pinned messages, links to messages, reporting, stickers, searching in messages.
- **Rooms (10):** spaces, favourites and low priority, roles and rights, banning, picture and address of a
  room, who may join and read, asking to join, public rooms of other servers, muting, marking as unread,
  the files of a room, upgraded rooms.
- **Account (11):** own name and picture, devices and ending their sessions, notification rules and
  keywords, ignored people, changing the password, closing the account, exporting and importing keys,
  signing in with a QR code.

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

**7. Notifications.** Without a device: an encrypted message makes a notification with its words, and
its link opens the room; run 30 times in a row, as the key can come after the message. On the
emulator: the question of the system, a notification while the app is in the background, and a tap
on it that opens the room. On the simulator: the question, and the notification in the
Notification Center; the tap was not tried there.
iOS stops an app soon after it is left, so news in the background need push. That part is written
(the token goes to every server as a pusher that never gets the words of a message), but **it was
never run**. It needs, from the owner: a push gateway such as Sygnal on a public address
(`push_gateway` in uxide.toml), an APNs key of a paid Apple team, and a Firebase project
(`google-services.json` for the app, a service account for the gateway).

**8. Calls.** Element Call runs in a web view, and the widget driver of the SDK gives it what it needs of
the room, but not its messages. A call between the simulator (ala) and the emulator (ola) in an encrypted
chat, over the LiveKit of dev/homeserver: picture both ways, sound published by both (nobody listened to
it). Without a device: that a running call is offered, and what Element Call is told.
Not tried: more than two people, a real phone, a call with the screen off or the app in the background
(the web view stops then), and `https://call.element.io`, which the app uses outside development. Calls
need a homeserver with a MatrixRTC backend (LiveKit); without one Element Call says so. A call does not
ring on a phone where the app is closed: that needs push.

**Size.** Release builds went from 102.9 to 35.9 MB on iOS before symbols are taken out, and from 187 to
74 MB on Android with three processors in one file; one processor needs 25 MB (31 December 2026).

**Known gaps.** Without sliding sync, classic sync is used, but no test server lacks it, so that was not tried. Threads are shown as plain replies. Formatted text (bold, lists, links) is shown as
the plain text that every message carries too. Videos and sounds are named, not played. Spaces are
left out of the list. When the server ends a session, the account and its keys are removed here.

## Decisions

- **Element Call is loaded, not shipped.** Its licence is the AGPL and that of Snug MIT or Apache, it
  would add about 20 MB, and web views give no camera to a page from a file. The address is
  `element_call` in uxide.toml; whoever publishes Snug can host the page themselves.
- **One tap, one action.** Everything that asks the server goes through `action::run`.
- **matrix-sdk-ui does the work.** `SyncService` syncs, `RoomListService` sorts and filters the
  rooms, `Timeline` builds the messages. The screens read the types of the SDK directly; there are
  no copies of them in Snug.
- **Newest first, by what the server says.** Sign-in: OAuth, then SSO, then password. Sync:
  sliding sync, then classic sync.
- **The browser of the system signs in**, and comes back over the link
  `io.github.k18k.snug:///signed-in`.
