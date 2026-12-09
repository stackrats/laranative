// Package browser opens links: in the phone's browser, in a browser over the app, or to sign in.
package browser

import (
	"context"

	laranative "laranative.com/go"
)

// Open opens url in the phone's browser.
func Open(ctx context.Context, url string) error {
	return open(ctx, "Browser.Open", url)
}

// OpenInApp opens url in a browser over the app, which the owner closes to come back.
func OpenInApp(ctx context.Context, url string) error {
	return open(ctx, "Browser.OpenInApp", url)
}

// OpenAuth opens url to sign in, such as with OAuth: the app opens again at its redirect.
func OpenAuth(ctx context.Context, url string) error {
	return open(ctx, "Browser.OpenAuth", url)
}

func open(ctx context.Context, function, url string) error {
	_, err := laranative.Call(ctx, function, map[string]any{"url": url})
	return err
}
