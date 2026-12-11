// Package microphone records audio, and says how loud it is as it records. The recording comes
// as [Recorded], with the file's path.
package microphone

import (
	"bytes"
	"context"
	"encoding/json"

	laranative "laranative.com/go"
)

const (
	// Recorded is the event a finished recording sends, with its `path` and the `id` it was given.
	Recorded = `LaraNative\Microphone\Recorded`
	// Cancelled is the event a recording stopped without a file sends.
	Cancelled = `LaraNative\Microphone\Cancelled`
)

// Start records, as m4a, for up to maxSeconds, or until [Stop] when it's 0.
func Start(ctx context.Context, id string, maxSeconds int) error {
	var limit any
	if maxSeconds > 0 {
		limit = maxSeconds
	}
	_, err := laranative.Call(ctx, "Microphone.Start", map[string]any{"id": id, "event": Recorded, "format": "m4a", "maxDuration": limit})
	return err
}

// Stop ends the recording, which then comes as [Recorded].
func Stop(ctx context.Context) error { return simple(ctx, "Microphone.Stop") }

// Pause pauses the recording.
func Pause(ctx context.Context) error { return simple(ctx, "Microphone.Pause") }

// Resume carries on with a paused recording.
func Resume(ctx context.Context) error { return simple(ctx, "Microphone.Resume") }

// Status is "recording", "paused" or "idle".
func Status(ctx context.Context) (string, error) {
	answer, err := laranative.Call(ctx, "Microphone.GetStatus", map[string]any{})
	if err != nil {
		return "", err
	}
	var result struct {
		Status *string `json:"status"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return "", &laranative.UnexpectedError{Function: "Microphone.GetStatus", Details: err.Error()}
		}
	}
	if result.Status == nil {
		return "idle", nil
	}
	return *result.Status, nil
}

// Level is how loud it is as it records, from 0 to 1.
func Level(ctx context.Context) (float64, error) {
	answer, err := laranative.Call(ctx, "Microphone.GetLevel", map[string]any{})
	if err != nil {
		return 0, err
	}
	var result struct {
		Level float64 `json:"level"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return 0, &laranative.UnexpectedError{Function: "Microphone.GetLevel", Details: err.Error()}
		}
	}
	return result.Level, nil
}

func simple(ctx context.Context, function string) error {
	_, err := laranative.Call(ctx, function, map[string]any{})
	return err
}
