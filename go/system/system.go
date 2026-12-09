// Package system reaches the phone's own settings for the app, and the screen: kept awake, and held
// upright or sideways.
package system

import (
	"context"

	laranative "laranative.com/go"
)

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
