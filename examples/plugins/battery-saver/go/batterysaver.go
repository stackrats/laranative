// Package batterysaver is the battery saver plugin's Go API: whether the phone is saving its
// battery (Battery Saver on Android, Low Power Mode on iOS), and the event when that changes. An
// example of someone else's LaraNative plugin, for a Laravel Go app.
package batterysaver

import (
	"context"
	"encoding/json"
	"fmt"

	laranative "laranative.com/go"
)

// Changed is the event the phone sends when it starts or stops saving its battery: {on}.
const Changed = `BatterySaver\Changed`

// IsOn reports whether the phone is saving its battery. It fails outside a native app, or in an
// app without the plugin.
func IsOn(ctx context.Context) (bool, error) {
	answer, err := laranative.Call(ctx, "BatterySaver.Status", map[string]any{})
	if err != nil {
		return false, err
	}
	var status struct {
		On *bool `json:"on"`
	}
	if err := json.Unmarshal(answer, &status); err != nil || status.On == nil {
		return false, fmt.Errorf("batterysaver: BatterySaver.Status answered %s", answer)
	}
	return *status.On, nil
}
