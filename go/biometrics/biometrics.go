// Package biometrics confirms it's the phone's owner: Face ID, a fingerprint, or the device's PIN.
package biometrics

import (
	"context"
	"errors"

	laranative "laranative.com/go"
)

// Status is whether the phone can check, and with what: 1 for a fingerprint, 2 for a face, 3 for
// an iris, 0 when it can't say. Error says why it can't, when it can't.
type Status struct {
	IsAvailable  bool    `json:"isAvailable"`
	BiometryType uint8   `json:"biometryType"`
	Error        *string `json:"error"`
}

// GetStatus returns whether the phone can check it's the owner.
func GetStatus(ctx context.Context) (Status, error) {
	answer, err := laranative.Call(ctx, "Biometrics.Status", map[string]any{})
	if err != nil {
		return Status{}, err
	}
	return laranative.Decode[Status]("Biometrics.Status", answer)
}

// Prompt asks the owner to confirm it's them, giving reason.
type Prompt struct {
	reason                       string
	title, subtitle, cancelTitle *string
	allowDeviceCredential        bool
}

// NewPrompt is a prompt that gives reason. The device's PIN is allowed unless told otherwise.
func NewPrompt(reason string) Prompt {
	return Prompt{reason: reason, allowDeviceCredential: true}
}

// Title is the prompt's title, on Android.
func (p Prompt) Title(title string) Prompt { p.title = &title; return p }

// Subtitle is the prompt's subtitle, on Android.
func (p Prompt) Subtitle(subtitle string) Prompt { p.subtitle = &subtitle; return p }

// CancelTitle is the cancel button's label.
func (p Prompt) CancelTitle(title string) Prompt { p.cancelTitle = &title; return p }

// AllowDeviceCredential says whether the device's PIN, pattern or password will do.
func (p Prompt) AllowDeviceCredential(allow bool) Prompt { p.allowDeviceCredential = allow; return p }

// Authenticate shows the prompt. It's true when it's the owner, false when they cancelled or
// didn't pass, and an error when the phone couldn't check, such as with nothing enrolled.
func (p Prompt) Authenticate(ctx context.Context) (bool, error) {
	_, err := laranative.Call(ctx, "Biometrics.Prompt", map[string]any{
		"reason": p.reason, "title": p.title, "subtitle": p.subtitle, "cancelTitle": p.cancelTitle,
		"allowDeviceCredential": p.allowDeviceCredential,
	})
	var failed *laranative.Error
	if errors.As(err, &failed) && isRefusal(failed.Code) {
		return false, nil
	}
	return err == nil, err
}

func isRefusal(code string) bool {
	switch code {
	case "userCancel", "systemCancel", "appCancel", "authenticationFailed", "userFallback":
		return true
	}
	return false
}
