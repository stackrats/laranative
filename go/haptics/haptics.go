// Package haptics taps and buzzes, to confirm an action or flag a problem.
package haptics

import (
	"context"

	laranative "laranative.com/go"
)

// Style is how an impact feels.
type Style string

const (
	Light  Style = "light"
	Medium Style = "medium"
	Heavy  Style = "heavy"
	Soft   Style = "soft"
	Rigid  Style = "rigid"
)

// Outcome is what a feedback says happened.
type Outcome string

const (
	Success Outcome = "success"
	Warning Outcome = "warning"
	Failure Outcome = "error"
)

// Impact is a tap, as of something landing.
func Impact(ctx context.Context, style Style) error {
	_, err := laranative.Call(ctx, "Haptics.Impact", map[string]any{"style": string(style)})
	return err
}

// Feedback says how something went: a success, a warning or a failure.
func Feedback(ctx context.Context, outcome Outcome) error {
	_, err := laranative.Call(ctx, "Haptics.Notification", map[string]any{"type": string(outcome)})
	return err
}

// Selection is the light tick of a choice changing.
func Selection(ctx context.Context) error {
	_, err := laranative.Call(ctx, "Haptics.Selection", map[string]any{})
	return err
}

// Vibrate buzzes for milliseconds.
func Vibrate(ctx context.Context, milliseconds int) error {
	_, err := laranative.Call(ctx, "Haptics.Vibrate", map[string]any{"duration": milliseconds})
	return err
}
