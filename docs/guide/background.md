# Background work

Queued jobs, scheduled tasks, and work that runs once the phone is back online, even with the app closed. This page covers what runs while the app's open, and how an outbox gets sent later.

## While the app's open

**Queued jobs** run in the app's own process. The app uses the database queue, with the skeleton's `jobs` table, and runs `queue:work --stop-when-empty` whenever jobs are waiting. Dispatch jobs as you would on a server: there's no worker to start, on the phone or under `laranative dev`.

**Scheduled tasks** run while the app's open: those due as it starts, then each minute, through `schedule:run` in the app's process. Closures, jobs and the app's own commands run; `exec` and `shell` tasks don't, as a phone doesn't let apps start processes.

## Once the phone's online

Some work waits on the network, such as results finished offline. `laranative::background` asks the phone for time once it's online, even if the app's closed by then:

```sh
laranative plugin add background
```

```rust
// Something's waiting on the network: ask for time once the phone's online.
laranative::background::when_online().await?;
```

When the phone gives the app its time, the app's listeners get `background::RUN`, and then its queued jobs run:

```rust title="src/listeners/mod.rs"
#[listener]
pub async fn on_native_event(event: Event<NativeEvent>) -> laravel::Result<()> {
    if laranative::network::came_online(&event) || laranative::background::is_run(&event) {
        crate::outbox::send_waiting().await?;
    }
    Ok(())
}
```

This listener sends what's waiting both ways: as soon as the phone comes back online with the app open (`network::CHANGED`), and in the background otherwise. Asking again before the phone's online asks once.

- **On Android**, WorkManager starts the app soon after the network's back, without its screens. Only secure storage, the network's status and the device answer native calls then; alerts and the like are unavailable.
- **On iOS**, the phone runs it when it suits the battery, as a processing task, which may be hours later. iOS may decline, when the owner has turned Background App Refresh off; the work then waits until the app next opens. The simulator never runs it.

Quest sends results finished offline to its leaderboard this way, and Notebook's synced tables catch up the same way, by themselves: [Syncing tables](tables.md#offline).

## A screen that shows it

A screen that says what's waiting can load again as it goes:

```rust
Screen::new(quest.title.clone())
    .reload_on(laranative::network::CHANGED)
    .reload_on(laranative::background::RUN)
```

## In Laravel Go

`background.WhenOnline(ctx)`, `background.Run` and `background.IsRun(event)`, with `network.CameOnline(event)`, from `laranative.com/go`.
