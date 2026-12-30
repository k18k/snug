# Snug: the brand

## Name

**Snug**, with the subtitle **A Matrix client**.

A snug is the small private room of a pub: warm, a few people, a door that closes. That is the
idea of the app: a quiet place to talk, where only the people in the room can hear.

- Write it "Snug": a capital S, never all capitals.
- "Matrix" is only ever a description ("a Matrix client", "works with Matrix"), never part of the
  name. See the [Matrix.org trademark policy](https://matrix.org/legal/trademark-policy/).
- If "Snug" is taken when the name is reserved in App Store Connect, the store name becomes
  "Snug Chat". The name in the app and here stays "Snug".

## Icon

`icon.svg` is the source; `../assets/icon.png` is made from it (1024 × 1024) and is what the app
uses. A speech bubble shaped like the door of a small room, with a keyhole: a conversation behind
a closed door.

The glyph stays well inside the middle two thirds of the square, so the round and rounded masks
of Android and iOS never cut it.

## Colours

Warm lamplight on a dark plum wall. One accent, used for what can be pressed and for your own
messages.

| Role | Light | Dark |
|---|---|---|
| Background | `#FBF6EF` | `#1C1620` |
| Surface (cards, bars) | `#FFFFFF` | `#2B2233` |
| Text | `#2B2233` | `#F4ECE2` |
| Secondary text | `#6B5E73` | `#B5A8BC` |
| Accent | `#A84B08` | `#FFB454` |
| Text on accent | `#FFFFFF` | `#2B2233` |
| Own message bubble | `#FFE6C2` | `#553409` |
| Other message bubble | `#F0E7DC` | `#382D41` |
| Danger | `#B3261E` | `#F2B8B5` |

The icon uses the dark pair: `#FFB454` on `#2B2233`.

Text, secondary text and the accent have a contrast of at least 4.5 : 1 (WCAG AA) on every
background above, and so has danger on the background and the surface. The lowest is the accent on
the other person's bubble in light mode, 4.7 : 1.

## Type

The font of the system: San Francisco on iOS, Roboto on Android. No font files ship with the app.
Sizes follow the user's text size setting.

## Voice

Plain and calm. Short sentences, no exclamation marks, no jargon: "room", not "channel"; "sign in",
not "authenticate". Errors say what happened and what to do next.

## Store texts

| Field | Text |
|---|---|
| Name (30) | Snug |
| Subtitle (30) | A Matrix client |
| Short description (80) | A quiet, private messenger for Matrix. Open source, written in Rust. |
| Category | Social Networking (App Store), Communication (Google Play) |

Both stores want a privacy policy address and, for Apple, a statement about encryption before the
first upload. Neither is written yet.
