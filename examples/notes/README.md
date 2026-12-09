# Notes

The smallest LaraNative app with web pages: a Laravel Rust app whose Vue page, through Inertia,
saves notes in the phone's own SQLite, shows the phone's details, and calls a toast and an alert.

```sh
npm ci
laranative dev                     # on your phone, through LaraNative Dev, with Vite's hot reload
laranative run android             # as an app of its own (or run ios, on a Mac)
cargo test
```

Most apps are better on native screens, which `laranative new` makes by default:
[Gallery](../gallery) and [Quest](../quest/README.md) show them. The guide's
[web pages](https://laranative.com/docs/web-pages) covers when pages suit.
