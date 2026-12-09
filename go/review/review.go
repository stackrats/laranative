// Package review asks for a rating, with the phone's own request: Google Play's in-app review, the
// App Store's. The phone decides whether it shows, and doesn't say.
package review

import (
	"context"

	laranative "laranative.com/go"
)

// Request asks for a rating, if the phone thinks it's a good time.
func Request(ctx context.Context) error {
	_, err := laranative.Call(ctx, "Review.Request", map[string]any{})
	return err
}
