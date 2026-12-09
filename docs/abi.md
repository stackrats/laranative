# LaraNative's application interface

A LaraNative app's shell is Rust. Laravel Rust runs in it directly. An application in any other
language runs in the same process as a library the shell loads: the webview's requests go to it in
memory, with no server and no open port, and its native calls come back the same way.

This is that library's interface: ten C functions, in [`abi/laranative.h`](../abi/laranative.h).
Laravel Go's library is built with `laranative.com/go/phone`. Any language that can export C
functions can implement it: Zig, C++, Swift, Kotlin/Native, or another Laravel. The smallest
implementation, [`abi/example/minimal.c`](../abi/example/minimal.c), is C with no framework.

| | Android | iOS | A computer (dev mode, tests) |
| --- | --- | --- | --- |
| The library | shared (`.so`), packaged in `jniLibs` | static archive, linked into the app | shared (`.so`, `.dylib`) |
| Laravel Go builds it with | `-buildmode=c-shared` | `-buildmode=c-archive` | `-buildmode=c-shared` |

`laranative-build`'s `go_app()` builds Laravel Go's as the platform needs, and in Rust,
`laranative_runtime::library::LibraryApp` runs it. An app's `native/src/lib.rs` names the one
that was built:

```rust
laranative_runtime::app! {
    name: "Hello",
    framework: laranative_runtime::built_library!(),
}
```

## Version

The library says which version of this interface it implements: `laranative_abi_version()`
returns `LARANATIVE_ABI_VERSION`, as its header had it when it was built. This is version **1**.

- Within a version, nothing changes: no function is removed, or changes its type or its meaning.
- Anything that would is a new version. The header's version goes up, and the shell supports both
  for a while: a range of versions it can run.
- The shell refuses a library whose version it doesn't support, before starting it, and says
  which to update: `laranative-runtime` for a library newer than the shell, the library's
  LaraNative package for an older one.

## The functions

The shell calls `laranative_abi_version`, then `laranative_start`, once. After that it calls any
function from any thread, at the same time as any other: a request may be answered while a stream
runs, an event is dispatched and the queue is worked.

| Function | What it does |
| --- | --- |
| `laranative_abi_version()` | The version the library implements. |
| `laranative_start(setup)` | Starts the application. `NULL` once it's ready, or why it couldn't start. |
| `laranative_handle(request, length, &response_length)` | Answers an HTTP/1.1 request with an HTTP/1.1 response. |
| `laranative_handle_stream(request, length, id, stream)` | Answers it as it comes: head, body parts, end. |
| `laranative_stream_cancel(id)` | The webview stopped reading the stream: stop, and send its end. |
| `laranative_event(name, payload)` | Runs the listeners for a native event. `NULL`, or a listener's error. |
| `laranative_connect(call, context)` | Where native calls go, once. Until then they're unavailable. |
| `laranative_answer(id, result, outcome)` | The shell's answer to a native call. |
| `laranative_work_queue()` | Runs the waiting jobs; returns once none is waiting or running. |
| `laranative_free(pointer)` | Frees what the functions return. |

### Memory and strings

- Strings are UTF-8 and NUL-terminated. Requests, responses and stream parts are bytes with a
  length.
- What a function returns (a started application's error, a response, an event's error), the
  library allocated and the shell frees with `laranative_free`.
- What the shell passes is the library's to read during the call. It copies what it keeps.
- The shell's callbacks (`call`, `stream`) may be called from any thread and stay valid while the
  process runs. The data they're passed is the shell's to read during the call.

### Setup

`laranative_start` is passed a JSON object:

```json
{
  "base_path": "/data/user/0/com.example.app/files/laravel",
  "origin": "http://laravel.localhost",
  "env": [["APP_NAME", "Notes"], ["APP_DEBUG", "false"]],
  "mode": "phone"
}
```

- `base_path`: the application's directory, with its `public`, `resources` and `storage`. On a
  phone the shell has installed the app's web files and views there.
- `origin`: the URL its pages load from. Requests carry it as their `Host`.
- `env`: settings over the application's own defaults, in order.
- `mode`: `phone`, inside the app on its own; or `dev`, on a computer for LaraNative Dev, where
  the application uses the project's own `.env` and database.

A library ignores what it doesn't know: later versions of the shell may pass more.

### Requests and responses

A request is HTTP/1.1, as a browser sends it: the request line with the path and query, the
headers (with `Host` and a `content-length`, never chunked), a blank line, then the body. The
response is the same: the status line, headers, a blank line, then the body, whole.

A streamed response is sent to `stream` in parts, each with the stream's `id`: its head (the status
line and headers, as HTTP/1.1, with no body) once, then each part of its body, then its end. Once
`laranative_stream_cancel` is called with its id, the library stops, sends the end, and returns.

### Native calls

The application calls the phone's functions, such as `Dialog.Toast`, through the shell. The
library calls `call(context, id, function, parameters)`, with the `context` it was given in
`laranative_connect`, its own number for the call, the function's name and its parameters as a
JSON object. The shell answers later, from any thread, with `laranative_answer(id, result,
outcome)`:

| `outcome` | `result` |
| --- | --- |
| 0, `LARANATIVE_OUTCOME_OK` | The function's result, as JSON. |
| 1, `LARANATIVE_OUTCOME_FAILED` | `{"function", "code", "message"}` |
| 2, `LARANATIVE_OUTCOME_UNAVAILABLE` | `null`: not on this phone, or no phone. |

The functions, their parameters and results are LaraNative's app API, which
[`conformance/`](../conformance) defines as data.

### Events

`laranative_event(name, payload)` runs the application's listeners for the native event `name`
(as `Dialog.ButtonPressed`), with its payload as JSON, and returns once they have.

### The queue in the background

When the phone gives the app time in the background, the shell calls `laranative_work_queue` and
ends that time when it returns: the library runs the waiting jobs first.

## Testing a library

- [`crates/laranative-runtime/tests/library_abi.rs`](../crates/laranative-runtime/tests/library_abi.rs)
  builds `abi/example/minimal.c` and runs it through the shell: every function, the version check,
  and a library missing a function.
- [`crates/laranative-runtime/tests/runtime_suite.rs`](../crates/laranative-runtime/tests/runtime_suite.rs)
  runs one suite of behaviour against every framework (Laravel Rust, and Laravel Go's library):
  pages, sessions, native calls, events, streams and the queue. A framework passes when it serves
  the suite's routes ([`conformance/runtime.md`](../conformance/runtime.md)).
- The runtime's tests check that `go/phone/laranative.h` is this header.
