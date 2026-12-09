# The runtime suite

One set of behaviours, run against every framework LaraNative runs, through the shell as a phone
app runs it: pages, requests whole, sessions, native calls, events, streams, and the queue in the
background. Where the conformance files (`*.json`) define the app API as data, this checks the
runtime underneath it.

The suite is [`crates/laranative-runtime/tests/suite`](../crates/laranative-runtime/tests/suite).
A framework passes when its app serves the routes below, and the suite passes against it:

- **Laravel Rust:** [`tests/runtime_suite.rs`](../crates/laranative-runtime/tests/runtime_suite.rs)
  adds the routes to the notes example.
- **Laravel Go:** [`laranative.com/go/suite`](../go/suite) has them, and `laranative.com/go/phone`
  adds them to an app built with `-tags laranative_suite`.
  [`tests/runtime_suite_go.rs`](../crates/laranative-runtime/tests/runtime_suite_go.rs) runs the
  suite against `examples/hello-go` built that way, as `scripts/check` does.

A new framework adds its routes, and a test that starts its app and runs the suite.

## The routes

The app is started with `APP_NAME` set to `LaraNative Suite`.

| Route | Answers |
| --- | --- |
| `GET /_suite/hello` | `200`, `hello` |
| `POST /_suite/echo` | The request as the app received it, as JSON: `{"method", "path", "query", "header", "length", "start"}`: `header` is the `x-suite` header, `length` the body's length in bytes, `start` its first 16 characters. With no CSRF check. |
| `GET /_suite/large?bytes=N` | `200`, `N` bytes of `x` |
| `GET /_suite/redirect` | A redirect to `/_suite/hello` |
| `GET /_suite/env` | `200`, the app's name |
| `GET /_suite/session/put?value=V` | Keeps `V` in the session; `200`, `kept` |
| `GET /_suite/session/get` | `200`, the value kept in the session, or nothing |
| `GET /_suite/call/{function}` | Calls the native function `{function}` with `{"from": "the suite"}`, and answers `{"result": ...}`, `{"error": "unavailable"}`, or `{"error": "native", "code", "message"}` |
| `GET /_suite/events` | `200`, the payload (JSON) of the last `LaraNative\Suite\Ping` event, or `null` |
| `GET /_suite/stream` | Server-sent events, as `text/event-stream`: data `1`, `2` and `3`, 50 ms apart |
| `GET /_suite/stream/endless` | Server-sent events every 20 ms until the reader goes |
| `GET /_suite/stream/ended` | `200`, how many endless streams have ended |
| `GET /_suite/queue?path=P` | Queues a job that writes `ran` to the file `P`; `200`, `queued` |

And a listener for native events: `LaraNative\Suite\Ping` keeps its payload for `/_suite/events`;
`LaraNative\Suite\Fail` fails with `the listener failed`.
