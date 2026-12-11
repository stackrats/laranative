// Package network says whether the phone is online, and how. The phone sends [Changed] when it
// goes online or offline.
package network

import (
	"bytes"
	"context"
	"encoding/json"

	laranative "laranative.com/go"
)

// Changed is the event the phone sends when it goes online or offline, with `connected` and
// `type`.
const Changed = laranative.NetworkChanged

// Status is the phone's connection: whether it's online, through what ("wifi", "cellular",
// "ethernet" or "unknown"), and whether it's metered or limited.
type Status struct {
	Connected     bool
	Kind          string
	IsExpensive   bool
	IsConstrained bool
}

// GetStatus returns the phone's connection.
func GetStatus(ctx context.Context) (Status, error) {
	answer, err := laranative.Call(ctx, "Network.Status", map[string]any{})
	if err != nil {
		return Status{}, err
	}
	var result struct {
		Connected     bool    `json:"connected"`
		Type          *string `json:"type"`
		IsExpensive   bool    `json:"isExpensive"`
		IsConstrained bool    `json:"isConstrained"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return Status{}, &laranative.UnexpectedError{Function: "Network.Status", Details: err.Error()}
		}
	}
	kind := "unknown"
	if result.Type != nil {
		kind = *result.Type
	}
	return Status{Connected: result.Connected, Kind: kind, IsExpensive: result.IsExpensive, IsConstrained: result.IsConstrained}, nil
}

// CameOnline reports whether event is the phone coming online.
func CameOnline(event laranative.NativeEvent) bool {
	var payload struct {
		Connected *bool `json:"connected"`
	}
	_ = json.Unmarshal(event.Payload, &payload)
	return event.Is(Changed) && payload.Connected != nil && *payload.Connected
}
