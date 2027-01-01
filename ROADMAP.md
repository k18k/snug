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
| 8 | Voice and video calls | done, sending the screen is missing |
| 9 | Messages like Element Web: formatted text, mentions, threads, polls, voice messages, videos, places, forwarding, any reaction, earlier versions, pins, links, reports, search, captions, what a link is about | done |
| 10 | Rooms and spaces like Element Web: spaces, favourites, roles, bans, who may join and read, address, picture, files, upgraded rooms, public rooms of other servers | done |
| 11 | Account and settings like Element Web: name, picture, devices, notification rules and words, ignored people, password, closing, keys as a file | done |

## What Element Web has and Snug does not

- **Signing in with a QR code**, and showing one for another device. The SDK can do it; no test server here offers it.
- **Sending stickers.** Element takes them from an integration server; those of others are shown.
- **Commands that begin with `/`**, whether somebody is online, and widgets of a room other than calls.
- **A place that follows somebody** (live location) is named, not shown.
- **Several joins in a row** each have a line; Element folds them into one.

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
(the token goes to every server as a pusher that never gets the words of a message; through Apple on
iOS and Firebase on Android), and the gateway of [push/](push/README.md) runs for the app of the stores.
The gateway learns the ID of a message only. The phone looks
for the message itself, also while the app is closed, and shows what it says: tried with real keys on the
emulator and in the simulator. A call rings: on the emulator over the lock screen, with answering, declining
and a caller who hangs up; on an iPhone 11 also while it is locked. **Not tried on phones with Android.**

**8. Calls.** Voice and video on a screen of the app, in both ways that Matrix has, with the microphone,
loudspeaker and cameras of the phone.

- *New calls* (MatrixRTC over LiveKit, with the call engine of Element), which Element X and Element Call make.
  Tried in an encrypted chat over dev/homeserver, between Snug on the simulator and Snug on the emulator: ringing,
  joining, the timer, mute, the loudspeaker, a picture both ways, the camera off and on, and hanging up. With
  Element Call in a browser: sound and picture both ways, from Android with its camera, and from iOS with made-up
  frames. The keys of a call go to every device
  of the people in it, as messages do, also to unconfirmed ones.
- *Old calls* for two (`m.call.*`, src/classic.rs). Snug answers them, and makes one when the server has no place for
  the new ones. Tried against the code for calls of Element Web (matrix-js-sdk 45.4) in a browser, encrypted:
  calling, answering, a picture both ways, declining on both sides, and giving up while it rings. Between two Snugs
  also a camera that comes later. Without a TURN server at the homeserver such a call works only if one phone can
  reach the other.
- *A locked iPhone*: an answered call stays one of the system, and the app joins behind the lock. The simulator has no
  screen for such calls and ends them at once, so there it was tried with that left out: the call ran before the app
  had a screen, and muting and hanging up by the system arrived. Tried the same way: a call that is answered behind
  another app, and other chats after it.
- *On an iPhone 11*, tried by hand on 1 January 2027: ringing and answering, also while it is locked, and the picture
  of its camera. Over matrix.org a call between a phone on Wi-Fi and one on LTE
  connected, too. Nobody has tried that with a homeserver that has neither LiveKit nor TURN.

The simulator has no camera and sent a test picture.
Tests join a new call and answer an old one without a device. **Not there yet:** sending the screen. **Not tried:**
a call over the lock screen of an Android phone, more than two people, turning the phone during a call, TURN, and a server for new calls that announces them
in the old way only.

**Size.** While developing on an iPhone: 74 MB. Release: 47 MB on iOS, and 53 MB on Android for one processor, some 15 to 20 MB of it for calls
(1 January 2027).

**9 to 11. Messages, rooms, account.** Without a device, against the test server and with a second person:
formatted text both ways, mentions, a thread, pins, a poll with a vote, finding an encrypted message, a
picture with its caption, what a link is about, the public rooms of a server, a room's rule for joining
and a person who asks, roles, a ban, a space with a room, favourites, name, devices, notification
words, the keys as a file, and the password. On the simulator and the emulator, light and dark:
formatted text, a poll, the page of a room, who may join, the settings, devices and notifications. A
long chat was opened 24 times on the simulator without a wrong row.
Not tried: recording and playing sound and video by hand, sending a place, public rooms of a server
that really is another one, and an upgraded room.

**Known gaps.** Without sliding sync, classic sync is used, but no test server lacks it, so that was not tried. When the server ends a session, the account and its keys are removed here.

## Decisions

- **The call engine of Element is in the app, and so Snug is under the AGPL.** It brings the keys of a call,
  getting back after a lost connection, and what Element X speaks. Only src/live.rs knows it.
- **One tap, one action.** What asks the server goes through `action::run`, which says what went wrong and
  keeps two buttons of a screen from running at the same time.
- **No previews of links in encrypted rooms.** The server looks at the page, so it would learn of the link.
- **matrix-sdk-ui does the work.** `SyncService` syncs, `RoomListService` sorts and filters the
  rooms, `Timeline` builds the messages. The screens read the types of the SDK directly; there are
  no copies of them in Snug.
- **Newest first, by what the server says.** Sign-in: OAuth, then SSO, then password. Sync:
  sliding sync, then classic sync.
- **The browser of the system signs in**, in a window over the app, and comes back to
  `io.github.k18k.snug:/signed-in`.
