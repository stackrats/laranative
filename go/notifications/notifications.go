// Package notifications shows notifications, now, later, or every day or week, even with the app
// closed, and registers for push from a server: Firebase on Android, APNs on iOS.
package notifications

import (
	"bytes"
	"context"
	"encoding/json"
	"time"

	laranative "laranative.com/go"
)

const (
	// Tapped is the event a tapped notification sends, with its `id` and `data`.
	Tapped = `LaraNative\Notifications\NotificationTapped`
	// TokenGenerated is the event a new push token sends.
	TokenGenerated = `LaraNative\Push\TokenGenerated`
	// PushReceived is the event a push received while the app was open sends.
	PushReceived = `LaraNative\Notifications\PushReceived`
)

// Tap is a tapped notification: its id, when it was the app's own, and the data it carried.
type Tap struct {
	ID   *int32
	Data json.RawMessage
}

// TapOf reads a tapped notification from event.
func TapOf(event laranative.NativeEvent) (Tap, bool) {
	if !event.Is(Tapped) {
		return Tap{}, false
	}
	tap := Tap{Data: data(event)}
	if id, ok := event.Integer("id"); ok && id >= 0 && id <= 1<<31-1 {
		id := int32(id)
		tap.ID = &id
	}
	return tap, true
}

// Push is a push received while the app was open.
type Push struct {
	Title, Body *string
	Data        json.RawMessage
}

// PushOf reads a push from event.
func PushOf(event laranative.NativeEvent) (Push, bool) {
	if !event.Is(PushReceived) {
		return Push{}, false
	}
	text := func(key string) *string {
		if value, ok := event.Text(key); ok {
			return &value
		}
		return nil
	}
	return Push{Title: text("title"), Body: text("body"), Data: data(event)}, true
}

func data(event laranative.NativeEvent) json.RawMessage {
	if field := event.Field("data"); field != nil {
		return field
	}
	return json.RawMessage("null")
}

// RegisterForPush asks for the phone's push token, for the app's server to send to.
func RegisterForPush(ctx context.Context) (string, error) {
	const function = "Notifications.RegisterForPush"
	answer, err := laranative.Call(ctx, function, map[string]any{})
	if err != nil {
		return "", err
	}
	var result struct {
		DeviceToken *string `json:"deviceToken"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return "", &laranative.UnexpectedError{Function: function, Details: err.Error()}
		}
	}
	if result.DeviceToken == nil {
		return "", &laranative.UnexpectedError{Function: function, Details: "no deviceToken in " + string(answer)}
	}
	return *result.DeviceToken, nil
}

// CanPush reports whether the app is set up for push.
func CanPush(ctx context.Context) (bool, error) {
	answer, err := laranative.Call(ctx, "Notifications.PushConfigured", map[string]any{})
	if err != nil {
		return false, err
	}
	var result struct {
		Configured bool `json:"configured"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return false, &laranative.UnexpectedError{Function: "Notifications.PushConfigured", Details: err.Error()}
		}
	}
	return result.Configured, nil
}

// UnregisterForPush stops push to this phone. account.SignOut calls it, so a signed-out phone gets
// none of the account's pushes.
func UnregisterForPush(ctx context.Context) error {
	_, err := laranative.Call(ctx, "Notifications.UnregisterForPush", map[string]any{})
	return err
}

// Notification is a notification to show, now or later.
type Notification struct {
	id    int32
	title string
	body  *string
	when  map[string]any
	extra any
}

// NewNotification is a notification with an id, which [Cancel] takes, and a title.
func NewNotification(id int32, title string) Notification {
	return Notification{id: id, title: title}
}

// Body is the notification's text.
func (n Notification) Body(body string) Notification { n.body = &body; return n }

// At shows the notification at a time, even with the app closed.
func (n Notification) At(at time.Time) Notification {
	n.when = map[string]any{"at": map[string]any{"date": at.UTC().Format("2006-01-02T15:04:05.000Z"), "allowWhileIdle": true}}
	return n
}

// After shows the notification after delay.
func (n Notification) After(delay time.Duration) Notification { return n.At(time.Now().Add(delay)) }

// Daily shows the notification every day at hour (0 to 23) and minute, by the clock on the phone,
// until it's cancelled with [Cancel]: at half past eight in the evening wherever the phone is,
// through daylight saving, and after the phone restarts. Showing another with the same id replaces
// it.
func (n Notification) Daily(hour, minute int) Notification {
	n.when = map[string]any{"every": map[string]any{"hour": hour, "minute": minute}}
	return n
}

// Weekly shows the notification every week on weekday, as [Notification.Daily] does every day.
func (n Notification) Weekly(weekday time.Weekday, hour, minute int) Notification {
	// The phone counts from Monday, 1, to Sunday, 7...
	day := int(weekday)
	if weekday == time.Sunday {
		day = 7
	}
	n.when = map[string]any{"every": map[string]any{"weekday": day, "hour": hour, "minute": minute}}
	return n
}

// Extra is data the notification carries, which its [Tap] has.
func (n Notification) Extra(extra any) Notification { n.extra = extra; return n }

// Show shows the notification, asking for permission first if it must.
func (n Notification) Show(ctx context.Context) error {
	permitted, err := IsPermitted(ctx)
	if err != nil {
		return err
	}
	if !permitted {
		if permitted, err = RequestPermission(ctx); err != nil {
			return err
		}
	}
	if !permitted {
		return &laranative.Error{
			Function: "Notifications.Show",
			Code:     "PERMISSION_DENIED",
			Message:  "the app may not show notifications: allow them in the app's settings",
		}
	}
	notification := map[string]any{"id": n.id, "title": n.title, "body": n.body}
	if n.extra != nil {
		notification["extra"] = n.extra
	}
	if n.when != nil {
		notification["schedule"] = n.when
	}
	_, err = laranative.Call(ctx, "Notifications.Show", notification)
	return err
}

// Cancel takes away the notifications with ids, shown or scheduled, those that come round again
// included.
func Cancel(ctx context.Context, ids ...int32) error {
	_, err := laranative.Call(ctx, "Notifications.Cancel", map[string]any{"notifications": append([]int32{}, ids...)})
	return err
}

// Pending returns the notifications scheduled and not shown yet, and those that come round again, as
// the phone describes them.
func Pending(ctx context.Context) ([]json.RawMessage, error) {
	answer, err := laranative.Call(ctx, "Notifications.Pending", map[string]any{})
	if err != nil {
		return nil, err
	}
	pending := []json.RawMessage{}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &pending); err != nil {
			return nil, &laranative.UnexpectedError{Function: "Notifications.Pending", Details: err.Error()}
		}
	}
	if pending == nil {
		pending = []json.RawMessage{}
	}
	return pending, nil
}

// IsPermitted reports whether the app may show notifications.
func IsPermitted(ctx context.Context) (bool, error) {
	return granted(ctx, "Notifications.CheckPermissions")
}

// RequestPermission asks the owner whether the app may show notifications.
func RequestPermission(ctx context.Context) (bool, error) {
	return granted(ctx, "Notifications.RequestPermissions")
}

func granted(ctx context.Context, function string) (bool, error) {
	answer, err := laranative.Call(ctx, function, map[string]any{})
	if err != nil {
		return false, err
	}
	var result struct {
		PermissionState string `json:"permissionState"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return false, &laranative.UnexpectedError{Function: function, Details: err.Error()}
		}
	}
	return result.PermissionState == "granted", nil
}

// SetBadge puts count on the app's icon, or none for 0: on iOS. Android shows a dot for the app's
// notifications by itself, with no count to set, so there it does nothing.
func SetBadge(ctx context.Context, count int) error {
	_, err := laranative.Call(ctx, "Notifications.SetBadge", map[string]any{"count": count})
	return err
}
