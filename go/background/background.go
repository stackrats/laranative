// Package background asks for time in the background once the phone is online, even with the app
// closed: `laranative plugin add background` includes it. The app's listeners then hear [Run], and
// its queued jobs run, as for an outbox of what was saved offline.
package background

import (
	"context"

	laranative "laranative.com/go"
)

// Run is the event the app's listeners hear when its time in the background comes.
const Run = `LaraNative\Background\Run`

// WhenOnline asks for time in the background once the phone is online. Asking again replaces the
// request.
func WhenOnline(ctx context.Context) error {
	_, err := laranative.Call(ctx, "Background.WhenOnline", map[string]any{})
	return err
}

// IsRun reports whether event is the app's time in the background.
func IsRun(event laranative.NativeEvent) bool {
	return event.Is(Run)
}
