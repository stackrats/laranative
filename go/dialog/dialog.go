// Package dialog shows alerts with buttons, and toasts.
package dialog

import (
	"context"

	laranative "laranative.com/go"
)

// ButtonPressed is the event an alert's button sends, with its `index`, `label` and the alert's
// `id`.
const ButtonPressed = `LaraNative\Dialog\ButtonPressed`

// Toast shows message briefly, at the bottom of the screen.
func Toast(ctx context.Context, message string) error {
	return laranative.Toast(ctx, message)
}

// Alert is an alert to show, with its buttons. The button pressed comes as [ButtonPressed].
type Alert struct {
	title, message string
	buttons        []string
	id             *string
}

// NewAlert is an alert with a title and message. With no buttons, it has an OK, in the phone's
// language.
func NewAlert(title, message string) Alert {
	return Alert{title: title, message: message}
}

// Button adds a button, after those added before.
func (a Alert) Button(label string) Alert {
	a.buttons = append(a.buttons[:len(a.buttons):len(a.buttons)], label)
	return a
}

// ID names the alert, so the listener of [ButtonPressed] knows which it was.
func (a Alert) ID(id string) Alert {
	a.id = &id
	return a
}

// Show shows the alert.
func (a Alert) Show(ctx context.Context) error {
	buttons := append([]string{}, a.buttons...)
	_, err := laranative.Call(ctx, "Dialog.Alert", map[string]any{
		"title": a.title, "message": a.message, "buttons": buttons, "id": a.id,
	})
	return err
}
