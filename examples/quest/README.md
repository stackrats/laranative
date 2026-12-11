# Quest

A checkpoint quest for teams, built with Laravel Rust and LaraNative: find the checkpoints, crack
the clues, beat the clock, and see where you placed. Every screen in the app is native, drawn by
Jetpack Compose on Android and SwiftUI on iOS; its website, for organisers, is Vue.

- **Join** by scanning the code at the start line, or typing it.
- **Find the checkpoints**, in any order: scan the code hidden there, photograph what the clue
  asks for, solve a riddle, or sing your answer. Each one buzzes when you get it.
- **Against the clock**, the phone says when five minutes are left and when time's up, even with
  the app closed.
- **Finish** with your face or fingerprint, so a pocket can't. The result goes to the
  leaderboard; offline, it waits on the phone and goes once you're back online, even if Quest is
  closed by then.
- **Organisers** make quests on the website, print the codes, and watch the leaderboard. On the
  phone, organiser mode opens with a face or fingerprint: making a quest a checkpoint at a time,
  the answer key with its codes, and resetting a quest to play it again.

Every phone has the **Starter Quest**, to play from wherever you are.

## Try it

Run `laranative dev` here. Once the console shows **Running**, scan its **Connect** QR in
LaraNative Dev. [First-time setup](../../README.md#get-started)

To play the starter quest's code, open organiser mode on the computer
(`http://localhost:8000/organiser`, no key needed while developing), then **Answers and codes**,
and scan it from the phone.

## What it uses

| On the phone | LaraNative |
| --- | --- |
| Scanning join codes and checkpoint codes | `scanner` |
| Photos for photo checkpoints, kept with the run | `camera`, as a native event |
| Voice answers, and playing them back | `microphone`, `audio` |
| How far each checkpoint is, and which way; where each was found | `geolocation` |
| Five minutes left, and time's up, as notifications | `notifications` (local, scheduled) |
| A buzz for each find, and each wrong answer | `haptics` |
| Finishing, and organiser mode, behind a face or fingerprint | `biometrics` |
| Results sent from an outbox once the phone's back online | `network`, `background`, Laravel's queue |
| Sharing the result | `share` |
| Join links that open the app | `links` (App Links, Universal Links) |
| Every screen, and the clock, which ticks on the phone | `view` (`countdown`, `stopwatch`) |

The screens are native: each route answers with a `laranative::view::Screen`, and a tap on one is a
request to the app. Laravel Rust runs inside the app, with its own SQLite database, and
`laranative run android --native-only` builds it with no WebView at all. The same routes, on the
deployed website, answer browsers with Vue pages, through Inertia: the front page, each quest's join
page and leaderboard, and organiser mode.

## How it stays fair

A phone downloads a quest with each answer (or code) only as a hash, salted with the quest's code,
and checks what players give against it, offline. When a result reaches the leaderboard, the
server checks the answers again itself and works out the points: a result can't claim a riddle it
didn't solve. Sending a result again is harmless: each run has its own key, and the leaderboard
keeps each once.

## Deploying the website

The same app is the website: organisers make quests there, and phones download them and send
results to it. Deploy it as any Laravel Rust app (see
[`docs/forge.md`](../../docs/forge.md) for Laravel Forge), with:

```sh
APP_ENV=production
APP_URL=https://quest.example.com         # join links and codes use it
QUEST_ORGANISER_KEY=                      # long and random: what organisers type
# The phone apps its join links open (docs/guide/links.md)
LARANATIVE_ANDROID_PACKAGE=com.laranative.quest
LARANATIVE_ANDROID_CERT_SHA256=
LARANATIVE_IOS_APP_ID=
```

Deployed (`APP_ENV=production`), the website has only quests' join pages, their leaderboards and
organiser mode with its key: quests are played in the app. `quest db:seed` makes a quest to start
with, **Round the Block** (`WALK42`).

## Tests

```sh
cargo test -p quest    # playing, the leaderboard, the outbox, organiser mode, the website
scripts/e2e            # on a phone or emulator, from the repository's root: the starter quest,
                       # and a result finished offline that reaches the leaderboard once
```

## License

MIT.
