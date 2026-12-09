// Package laranative gives a Laravel Go application the phone's features when it runs inside a
// LaraNative app: alerts and toasts, the device, and the events the phone sends, such as a photo
// taken. Its function and event names are those Laravel Rust's `laranative` crate uses.
//
// Outside a phone app every call returns [ErrUnavailable], so the same application still deploys
// to a server.
//
//	func Store(r *web.Request) *web.Response {
//		// ...save the note...
//		_ = laranative.Toast(r.Context(), "Note saved")
//		return web.RedirectRoute("notes.index")
//	}
package laranative

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"sync"
)

// ErrUnavailable is what calls return outside a native app, or before the phone is connected.
var ErrUnavailable = errors.New("laranative: not running in a native app")

// Error is a native function's failure, as the phone reported it.
type Error struct {
	Function string
	Code     string
	Message  string
}

func (e *Error) Error() string {
	return fmt.Sprintf("laranative: %s failed (%s): %s", e.Function, e.Code, e.Message)
}

// UnexpectedError is a native function's answer that isn't what it should be.
type UnexpectedError struct {
	Function string
	Details  string
}

func (e *UnexpectedError) Error() string {
	return fmt.Sprintf("laranative: %s returned an unexpected result: %s", e.Function, e.Details)
}

// Decode reads a native function's answer into T, or says it's unexpected.
func Decode[T any](function string, answer json.RawMessage) (T, error) {
	var value T
	if err := json.Unmarshal(answer, &value); err != nil {
		return value, &UnexpectedError{Function: function, Details: err.Error()}
	}
	return value, nil
}

// Bridge runs native functions on the device. The phone app's shell provides it.
type Bridge interface {
	Call(ctx context.Context, function string, parameters json.RawMessage) (json.RawMessage, error)
}

var (
	installed Bridge
	lock      sync.RWMutex
)

// Install makes bridge the one calls go to. The first one installed stays: it reports whether
// bridge was installed.
func Install(bridge Bridge) bool {
	lock.Lock()
	defer lock.Unlock()
	if installed != nil {
		return false
	}
	installed = bridge
	return true
}

// IsAvailable reports whether the application runs in a native app that can run native functions.
func IsAvailable() bool {
	lock.RLock()
	defer lock.RUnlock()
	return installed != nil
}

var forgetting []func()

// OnPhoneChanged runs forget when another phone is on the other end of the bridge: the feature
// packages forget what they remembered about the last one, such as the device's details.
func OnPhoneChanged(forget func()) {
	lock.Lock()
	defer lock.Unlock()
	forgetting = append(forgetting, forget)
}

// PhoneChanged says another phone is on the other end of the bridge, such as when a different
// one connects to the dev server.
func PhoneChanged() {
	lock.RLock()
	forget := append([]func(){}, forgetting...)
	lock.RUnlock()
	for _, f := range forget {
		f()
	}
}

// Call runs the native function named function, such as "Dialog.Toast", with parameters, and
// returns its result as JSON.
func Call(ctx context.Context, function string, parameters any) (json.RawMessage, error) {
	lock.RLock()
	bridge := installed
	lock.RUnlock()
	if bridge == nil {
		return nil, ErrUnavailable
	}
	encoded, err := json.Marshal(parameters)
	if err != nil {
		return nil, fmt.Errorf("laranative: the parameters for %s aren't JSON: %w", function, err)
	}
	return bridge.Call(ctx, function, encoded)
}

// Toast shows message briefly, at the bottom of the screen. It's dialog.Toast, kept here as the
// first call an app makes.
func Toast(ctx context.Context, message string) error {
	_, err := Call(ctx, "Dialog.Toast", map[string]string{"message": message, "duration": "short"})
	return err
}

// Remote is where the phone reaches the app's server: a route of its own, such as
// https://example.com/api/sync/tasks, and the token it's asked with, as Authorization: Bearer.
// account.Account.Remote makes one for the signed-in account.
type Remote struct {
	URL    string
	Bearer string
}

// String is the remote without its token, which stays out of logs.
func (r Remote) String() string { return fmt.Sprintf("Remote{URL: %q}", r.URL) }

// GoString is the remote without its token, for %#v.
func (r Remote) GoString() string { return r.String() }

// NativeEvent is something that happened on the phone, such as a photo taken or an alert's button
// pressed. Listen for it like any other event:
//
//	laravel.Listen(func(ctx context.Context, event laranative.NativeEvent) error {
//		if event.Is(laranative.NetworkChanged) { ... }
//		return nil
//	})
type NativeEvent struct {
	// Name is the event's, such as `LaraNative\Camera\PhotoTaken`.
	Name    string
	Payload json.RawMessage
}

// Is reports whether the event is the one named name.
func (e NativeEvent) Is(name string) bool {
	return e.Name == name
}

// Text is a string in the payload, such as the id a call was given.
func (e NativeEvent) Text(key string) (string, bool) {
	value, ok := e.field(key).(string)
	return value, ok
}

// Integer is a whole number in the payload, such as an alert button's index.
func (e NativeEvent) Integer(key string) (int64, bool) {
	value, ok := e.field(key).(float64)
	if !ok || value != float64(int64(value)) {
		return 0, false
	}
	return int64(value), true
}

// Field is a value in the payload, as JSON, or nil.
func (e NativeEvent) Field(key string) json.RawMessage {
	var fields map[string]json.RawMessage
	if json.Unmarshal(e.Payload, &fields) != nil {
		return nil
	}
	return fields[key]
}

func (e NativeEvent) field(key string) any {
	var value any
	if raw := e.Field(key); raw != nil && json.Unmarshal(raw, &value) == nil {
		return value
	}
	return nil
}

// NetworkChanged is the event the phone sends when it goes online or offline, with
// `{"connected": bool, "type": "wifi"}`.
const NetworkChanged = `LaraNative\Network\Changed`
