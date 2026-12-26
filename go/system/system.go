// Package system reaches the phone's own settings for the app, and the screen: kept awake, held
// upright or sideways, and kept private; and says when the owner leaves the app and comes back.
package system

import (
	"context"
	"time"

	laranative "laranative.com/go"
)

const (
	// Resumed is the event of the owner coming back to the app, from another or from the home
	// screen: [ResumedOf] says how long they were away. The app opening afresh isn't one.
	Resumed = `LaraNative\System\Resumed`
	// Paused is the event of the owner leaving the app, for another or for the home screen, or
	// locking the phone. The app may be closed any time after, without another word: it's when to
	// save what isn't saved. The phone gives the app a few seconds for it.
	Paused = `LaraNative\System\Paused`
)

// ResumedOf says how long the owner was away, when event is them coming back: an app that keeps
// secrets may ask who it is again, and one that shows news may fetch it.
func ResumedOf(event laranative.NativeEvent) (time.Duration, bool) {
	if !event.Is(Resumed) {
		return 0, false
	}
	seconds, _ := event.Integer("seconds")
	return time.Duration(max(seconds, 0)) * time.Second, true
}

// OpenAppSettings opens the app's settings, such as to allow a permission it was refused.
func OpenAppSettings(ctx context.Context) error {
	_, err := laranative.Call(ctx, "System.OpenAppSettings", map[string]any{})
	return err
}

// KeepAwake keeps the screen on while the app's open, or (false) lets it sleep again.
func KeepAwake(ctx context.Context, on bool) error {
	_, err := laranative.Call(ctx, "System.KeepAwake", map[string]any{"on": on})
	return err
}

// Orientation is which way the app's screens are held.
type Orientation string

const (
	Portrait  Orientation = "portrait"
	Landscape Orientation = "landscape"
	// Any lets them turn as the phone does, as the app is by itself.
	Any Orientation = "any"
)

// LockOrientation holds the app's screens one way, or lets them turn again with [Any].
func LockOrientation(ctx context.Context, orientation Orientation) error {
	_, err := laranative.Call(ctx, "System.Orientation", map[string]any{"orientation": string(orientation)})
	return err
}

// PrivacyScreen keeps what the app shows private, or (false) lets it be seen as other apps are,
// until the app closes. On Android, screenshots, screen recordings and the list of recent apps show
// nothing of it. iOS lets no app stop a screenshot, so there the app is covered in the list of
// recent apps, and whenever the owner is on their way out of it.
func PrivacyScreen(ctx context.Context, on bool) error {
	_, err := laranative.Call(ctx, "System.PrivacyScreen", map[string]any{"on": on})
	return err
}
