// Package photos saves photos and videos to the phone's library.
package photos

import (
	"context"

	laranative "laranative.com/go"
)

// Save saves the photo or video at path, a file the app has, to the phone's library.
func Save(ctx context.Context, path string) error {
	_, err := laranative.Call(ctx, "Photos.Save", map[string]any{"path": path})
	return err
}
