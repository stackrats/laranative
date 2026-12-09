package view

import (
	"context"
	"encoding/json"

	"go.laravel.com/event"

	laranative "laranative.com/go"
)

// Notify says name happened, as the phone says a native event has: the app's listeners hear it,
// with payload, and then the screens showing that reload on it ([Screen.ReloadOn]) load again,
// keeping what's typed into them. It's for a change the app makes itself, such as data that came
// from its server. Screens that can't be told, outside a native app, are left as they are.
func Notify(ctx context.Context, name string, payload any) error {
	encoded, err := json.Marshal(payload)
	if err != nil {
		return err
	}
	if err := event.Dispatch(ctx, laranative.NativeEvent{Name: name, Payload: encoded}); err != nil {
		return err
	}
	_, _ = laranative.Call(ctx, "View.Event", map[string]any{"event": name})
	return nil
}
