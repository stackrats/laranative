# Hello Go

A Laravel Go app, made with `laravel new --go`, as a LaraNative phone app. It shows the Go side of
LaraNative: a native call (`/native/toast` calls `laranative.Toast`), a screen written as a Go
template (`/places`, from `resources/views/places/index.html`), and a server that phones sign in
to, sync their tasks with, and share their push tokens with (`routes/api.go`).

```sh
laranative dev                     # on your phone, through LaraNative Dev
laranative run android             # as an app of its own (or run ios, on a Mac)
```

Its tests need a database, as Laravel Go's do:

```sh
DATABASE_URL=postgres://postgres@127.0.0.1/laravel go test ./...
```

`native/` is its phone app: [how it's built](native/README.md). The guide's
[LaraNative for Go](https://laranative.com/docs/go) covers the rest.
