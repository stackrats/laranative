// Package device tells the app about the phone: its name and model, its battery, and buzzes it and
// turns its torch on.
package device

import (
	"context"
	"encoding/json"
	"sync"

	laranative "laranative.com/go"
)

// Info is what the phone says about itself. A detail it doesn't give is nil.
type Info struct {
	Name            *string `json:"name"`
	Model           *string `json:"model"`
	Platform        *string `json:"platform"`
	OperatingSystem *string `json:"operatingSystem"`
	OSVersion       *string `json:"osVersion"`
	Manufacturer    *string `json:"manufacturer"`
	IsVirtual       *bool   `json:"isVirtual"`
	WebViewVersion  *string `json:"webViewVersion"`
}

// Battery is the battery's charge, from 0 to 1, and whether it's charging. Either is nil when the
// phone doesn't say.
type Battery struct {
	Level      *float64 `json:"batteryLevel"`
	IsCharging *bool    `json:"isCharging"`
}

var (
	known *Info
	lock  sync.Mutex
)

func init() {
	laranative.OnPhoneChanged(func() {
		lock.Lock()
		known = nil
		lock.Unlock()
	})
}

// GetInfo returns what the phone says about itself. It's asked once and remembered.
func GetInfo(ctx context.Context) (Info, error) {
	lock.Lock()
	if known != nil {
		info := *known
		lock.Unlock()
		return info, nil
	}
	lock.Unlock()

	answer, err := laranative.Call(ctx, "Device.GetInfo", map[string]any{})
	if err != nil {
		return Info{}, err
	}
	info, err := decode[Info]("Device.GetInfo", answer)
	if err != nil {
		return Info{}, err
	}
	lock.Lock()
	known = &info
	lock.Unlock()
	return info, nil
}

// GetBattery returns the battery's charge and whether it's charging.
func GetBattery(ctx context.Context) (Battery, error) {
	answer, err := laranative.Call(ctx, "Device.GetBatteryInfo", map[string]any{})
	if err != nil {
		return Battery{}, err
	}
	battery, err := decode[Battery]("Device.GetBatteryInfo", answer)
	if battery.Level != nil && (*battery.Level < 0 || *battery.Level > 1) {
		battery.Level = nil
	}
	return battery, err
}

// Vibrate buzzes the phone briefly.
func Vibrate(ctx context.Context) error {
	_, err := laranative.Call(ctx, "Device.Vibrate", map[string]any{})
	return err
}

// Flashlight turns the phone's torch on, or (false) off. It goes off by itself when the app closes,
// and the camera may turn it off, as for a photo or a scan. It fails on a device with no flash, such
// as most tablets.
func Flashlight(ctx context.Context, on bool) error {
	_, err := laranative.Call(ctx, "Device.Flashlight", map[string]any{"on": on})
	return err
}

// decode reads an answer whose details may be under `info`, as JSON or as a string of it, and may
// be an `error`.
func decode[T any](function string, answer json.RawMessage) (T, error) {
	var zero T
	details := answer
	var wrapped struct {
		Info json.RawMessage `json:"info"`
	}
	if json.Unmarshal(answer, &wrapped) == nil && wrapped.Info != nil {
		details = wrapped.Info
		var text string
		if json.Unmarshal(wrapped.Info, &text) == nil {
			details = json.RawMessage(text)
		}
	}
	var failed struct {
		Error *string `json:"error"`
	}
	if json.Unmarshal(details, &failed) == nil && failed.Error != nil {
		return zero, &laranative.UnexpectedError{Function: function, Details: *failed.Error}
	}
	return laranative.Decode[T](function, details)
}
