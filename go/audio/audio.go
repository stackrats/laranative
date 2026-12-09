// Package audio plays the app's local recordings.
package audio

import (
	"context"

	laranative "laranative.com/go"
)

// Play plays the audio file at path, such as a voice note the microphone recorded.
func Play(ctx context.Context, path string) error {
	_, err := laranative.Call(ctx, "Audio.Play", map[string]any{"path": path})
	return err
}

// Stop stops what's playing.
func Stop(ctx context.Context) error {
	_, err := laranative.Call(ctx, "Audio.Stop", map[string]any{})
	return err
}
