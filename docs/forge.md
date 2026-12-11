# Deploying on Laravel Forge

Forge has no Laravel Rust site type yet, but a Laravel Rust app is one binary: Forge builds it,
keeps it running as a daemon, and puts Nginx, with HTTPS, in front of it. This is how a Quest
server (`examples/quest`) runs: the website organisers make quests on, and the leaderboard phones
send results to. laranative.com runs the same way, from its own repository,
[`stackrats/laranative.com`](https://github.com/stackrats/laranative.com), whose README has its
steps.

## The server, once

1. In Forge, create an **App server** (Ubuntu). Nginx and Supervisor come with it.
2. Install Rust for the `forge` user, in Forge's **Commands** or over SSH as `forge`:

   ```sh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
   ```

   The repository's `rust-toolchain.toml` picks the version; the first deploy installs it. Quest
   builds its frontend too, so the server needs Node.js (Forge installs it).
3. On a small server, compiling can run out of memory: add 2 GB of swap
   (`sudo fallocate -l 2G /swapfile && sudo chmod 600 /swapfile && sudo mkswap /swapfile && sudo swapon /swapfile`,
   and add it to `/etc/fstab`), or set `CARGO_BUILD_JOBS=2` in the deploy script.

## The site

1. **New site**: its domain (`quest.example.com`), project type **Other** (or Static HTML), and
   the repository with Quest in it, branch `main`.
2. **Web directory**: `/examples/quest/public`. Nginx serves its files itself; everything else
   goes to the app.
3. **Environment**: Forge writes it to `.env` at the repository's root; the deploy script links the
   app's folder to it.

   ```ini
   APP_NAME=Quest
   APP_ENV=production
   APP_DEBUG=false
   APP_KEY=                      # ../../target/release/quest key:generate --show
   APP_URL=https://quest.example.com
   SERVER_PORT=8002              # its own port: 8000, the default, may be another app's
   LOG_CHANNEL=stderr

   DB_CONNECTION=sqlite
   DATABASE_URL=sqlite://storage/app/database.sqlite?mode=rwc
   SESSION_DRIVER=database
   CACHE_STORE=database
   QUEUE_CONNECTION=database

   # What organisers type to open organiser mode: long and random
   QUEST_ORGANISER_KEY=

   # The phone apps its join links open (guide/links.md)
   LARANATIVE_ANDROID_PACKAGE=com.laranative.quest
   LARANATIVE_ANDROID_CERT_SHA256=
   LARANATIVE_IOS_APP_ID=
   ```

4. **Deploy script**:

   ```sh
   set -e
   cd $FORGE_SITE_PATH
   git pull origin $FORGE_SITE_BRANCH

   cd examples/quest
   ln -sf ../../.env .env
   npm ci && npm run build
   $HOME/.cargo/bin/cargo build --release --locked -p quest
   ../../target/release/quest migrate --force

   # The daemon starts the new binary: Supervisor restarts it once the old one has finished its
   # requests and stopped...
   pkill -TERM -x quest || true
   ```

   The first time, also make Quest's demo quest, **Round the Block** (`WALK42`):
   `../../target/release/quest db:seed --force`.
5. **Daemon** (server → Daemons), so it starts with the server and comes back if it stops:
   - Command: `/home/forge/quest.example.com/target/release/quest`
   - Directory: `/home/forge/quest.example.com/examples/quest`
   - User: `forge`
   - Stop wait seconds: 25 (Laravel Rust finishes its requests in up to 20)
6. **Nginx**: edit the site's configuration (Files → Edit Nginx Configuration). Replace its
   `location / { ... }` block, and remove the `location ~ \.php$` block:

   ```nginx
   location / {
       try_files $uri @app;
   }

   location @app {
       proxy_pass http://127.0.0.1:8002;   # SERVER_PORT
       proxy_http_version 1.1;
       proxy_set_header Host $host;
       proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
       proxy_set_header X-Forwarded-Proto $scheme;
       proxy_set_header Connection "";
       proxy_read_timeout 60s;
   }
   ```

   Quest listens on `127.0.0.1`, Laravel Rust's default, which only this server can reach (never
   set `SERVER_HOST=0.0.0.0` here). It trusts `X-Forwarded-*` from this server only, so its rate
   limits count each phone rather than Nginx.
7. **SSL**: Let's Encrypt. Turn on the HTTPS redirect.
8. **Deploy now**, and check:

   ```sh
   curl -sI https://quest.example.com/ | head -1          # 200
   curl -s https://quest.example.com/api/quests/WALK42     # the demo quest, its answers as hashes
   ```

Deployed (`APP_ENV=production`), Quest's website has only its quests' join pages, their
leaderboards, and organiser mode with its key: quests are played in the app.
