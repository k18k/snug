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

`icon.svg` is the source; `../assets/icon.png` is made from it with
`sips -s format png brand/icon.svg --out assets/icon.png` (1024 × 1024) and is what the app uses.

One slim line that holds a dot: somebody in an arm, a ball that fits its cup. One arm is longer, so
the mark is never a letter and leans like a gesture. There is no speech bubble, because every other
messenger has one.

- Two flat shapes, ink on lime. No gradient, no shadow: the system adds its own depth.
- On a dark ground the same mark is lime on ink. It has no other colours.
- The mark stays inside the middle two thirds of the square, so no mask of a phone cuts it.

## Colours

Ink and one loud lime. The lime is for your own messages, for what is new, and in dark mode for
what can be pressed. Everything else is quiet.

| Role | Light | Dark |
|---|---|---|
| Background | `#F7F7F4` | `#101013` |
| Surface (cards, bars) | `#FFFFFF` | `#1C1C21` |
| Text | `#16161A` | `#F5F5F2` |
| Secondary text | `#5F5F68` | `#ABABB5` |
| Accent | `#16161A` | `#D3FF4A` |
| Text on accent | `#D3FF4A` | `#16161A` |
| Own message bubble | `#D3FF4A` | `#343F14` |
| Other message bubble | `#ECECE8` | `#2A2A31` |
| Danger | `#B3261E` | `#FF8A80` |

Lime on white cannot be read, so in light mode it is only ever a ground with ink on it, never a
text or an icon.

Text, secondary text, the accent and danger have a contrast of at least 4.5 : 1 (WCAG AA) on every
ground above that they stand on.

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
