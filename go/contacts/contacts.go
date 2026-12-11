// Package contacts asks for a contact's phone number or email address, with the phone's own
// contact picker: the app sees only what the owner picks, so it asks for no permission.
package contacts

import (
	"bytes"
	"context"
	"encoding/json"

	laranative "laranative.com/go"
)

// Picked is what the owner picked: the contact's name, and the phone number or email address.
type Picked struct {
	Name  string `json:"name"`
	Value string `json:"value"`
}

// PhoneNumber asks for a contact's phone number: false when the owner doesn't pick one.
func PhoneNumber(ctx context.Context) (Picked, bool, error) { return pick(ctx, "phone") }

// Email asks for a contact's email address: false when the owner doesn't pick one.
func Email(ctx context.Context) (Picked, bool, error) { return pick(ctx, "email") }

func pick(ctx context.Context, detail string) (Picked, bool, error) {
	answer, err := laranative.Call(ctx, "Contacts.Pick", map[string]any{"detail": detail})
	if err != nil {
		return Picked{}, false, err
	}
	var result struct {
		Contact *Picked `json:"contact"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return Picked{}, false, &laranative.UnexpectedError{Function: "Contacts.Pick", Details: err.Error()}
		}
	}
	if result.Contact == nil {
		return Picked{}, false, nil
	}
	return *result.Contact, true, nil
}
