# The conformance suite

What LaraNative's app API does, as data that every language's API is held to. Laravel Rust's API
is the reference: it writes these files, and LaraNative for Go's tests read them. So the two can't
drift apart, and a new language starts with its checklist.

| File | Each case has |
| --- | --- |
| `calls.json` | The phone's `answers`, by function: a result, or `{"error": {"code", "message"}}` for a failure. The `calls` the API makes, in order, each a `function` and its `parameters`. What it `returns`: `null` for nothing, a value, or `{"error": {"kind", "function", "code", "message"}}`. |
| `events.json` | A native `event` (`name`, `payload`) and what the event helpers make of it. |
| `functions.json` | Plain functions' `input` and what they return: distances, bearings, the links files. |
| `screens.json` | A native screen, as the JSON Compose and SwiftUI draw. |
| `markup/<case>.html` | The same screens written as markup, as a screen's template renders: each must make its case's screen in `screens.json`. |

Values are compared as JSON values: key order doesn't matter, numbers are numbers.

- **Rust** writes and checks them: `crates/laranative/tests/conformance.rs`. After a deliberate
  change, rewrite them with `LARANATIVE_BLESS=1 cargo test -p laranative --test conformance`.
- **Go** checks them: `go/conformance_test.go`, run by `scripts/check`, the markup included.
- **A new language** implements each case, as the Go test does. Its test should fail for a case in
  the files it hasn't implemented, and for one it has that the files don't.
