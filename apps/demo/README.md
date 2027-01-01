# The demo on laranative.com

A small Laravel app with native screens, and the server that gives a copy of it to each phone that
scans the demo code on [laranative.com](https://laranative.com). The app opens in
[LaraNative Dev](https://laranative.com/app), with nothing to install on a computer.

- `src/` is the app: a reading list, and what a phone can do. `laranative dev` runs it here as it
  does any other.
- `server/` is the server. Each code gets its own process, with its own database, in a directory
  that's deleted soon after the phone leaves.

```sh
cargo test -p laranative-demo -p laranative-demo-server
```

## Trying it

```sh
export DEMO_URL=https://192.168.1.20:8443     # this computer, as a phone reaches it
cargo run --release -p laranative-demo-server
cargo run --release -p laranative-demo-server code
```

`code` prints the two settings the website makes codes from. By hand, a code is
`https://laranative.com/connect#url=$DEMO_URL&token=<32 random letters>&key=$DEMO_KEY`.

## In LaraNative Dev

From 0.1.6, LaraNative Dev knows the demo by its key ([demo.rs](../dev-app/src/demo.rs)). Its home screen
has **Try the demo**, and a code for the demo opens without the warning a server on the internet gets.
In return, the phone refuses the demo most of what an app can ask for: it has to be on the list there.
To show something new, add it there first, and wait until phones have that version.

## What it keeps

Nothing after a visit. A visitor's database goes with their copy of the app: 90 seconds after the
phone leaves (one that lost its signal is noticed within a minute), or half an hour after it arrived.
If the server is killed, the next one deletes what it left when it starts, so don't leave it stopped.

So that one network can't take every place, the server holds a visitor's network address in memory
while their copy exists, or for ten minutes after it started if that's longer. A phone also sends its
name, which may be its owner's: the server takes that out before the app sees it. It logs how many
visitors it has, and nothing about them. The app asks for no typed text, camera, photos, location or
contacts.

LaraNative Dev's App Store and Google Play privacy answers, and the policy on laranative.com,
depend on all of this: change them together.

## What it refuses

A phone reaches the app's own routes, and the WebSocket that shows them. The dev server's files and
console aren't served. It also refuses:

- bodies or headers over 16 KB, messages over 4 KB, and more than 2,000 of them all in a visit
- a second phone on a code whose phone still answers
- more phones from one network than half its places, or 20, and 40 visits from one in ten minutes
- more than 200 connections from one network, or 2,000 in all

When the demo's full, LaraNative Dev says so and waits for a place.

Each copy of the app is limited too, on Linux: 48 MB more memory than it starts with, 16 MB files and
512 open ones. If the computer runs out of memory all the same, it stops a copy before the server.
None of this stops someone with many networks from filling every place. It keeps them from doing more
than that.

## Running it on Laravel Forge

It needs a name of its own, `demo.laranative.com`, and a port open to everyone. The key in the code
proves the server to the phone, so there's no certificate, and nginx can't stand in front.

Use a small server with nothing else on it. 1 GB of memory runs it, but can't build it, so GitHub
does ([demo.yml](../../.github/workflows/demo.yml)) as it changes on `main`, and the server
downloads it.

New server → **Laravel VPS**, a **Worker server**, the smallest: it has no website, so it opens only
SSH. Under **Settings → Network**, open port 8443 to everyone. Point `demo.laranative.com` at it, as
"DNS only" in Cloudflare.

Then a recipe, run as `forge`, which installs it, and updates it when it's run again:

```sh
set -e
mkdir -p "$HOME/demo/new"
cd "$HOME/demo/new"
from=https://github.com/stackrats/laranative/releases/download/demo
curl -fsSLO "$from/laranative-demo-server.sha256"
curl -fsSLO "$from/laranative-demo-server"
sha256sum --check laranative-demo-server.sha256
chmod +x laranative-demo-server
mv laranative-demo-server ..
pkill -TERM -xf "$HOME/demo/laranative-demo-server" || true
```

And a background process, as `forge`, in `/home/forge/demo`, which starts it again after an update:

```sh
env TMPDIR=/dev/shm DEMO_URL=https://demo.laranative.com:8443 DEMO_VISITORS=20 /home/forge/demo/laranative-demo-server
```

`TMPDIR=/dev/shm` keeps the visitors' databases in memory, so nothing about them is ever on the disk.

Put what `laranative-demo-server code` prints, run there with the same `DEMO_URL`, in the website's
environment. Back up `demo.key`. With another key, codes made before don't open, and LaraNative Dev's
**Try the demo** doesn't either until phones have a version that knows the new one.

Each visitor takes about 10 MB of memory, and one who's trying to use it all up can take 50 MB. One
network has half the places, so 20 places need 500 MB for a determined one: set `DEMO_VISITORS` to what
fits.
