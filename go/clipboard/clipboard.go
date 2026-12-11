// Package clipboard copies and pastes text.
package clipboard

import (
	"bytes"
	"context"
	"encoding/json"

	laranative "laranative.com/go"
)

// Write puts text on the clipboard.
func Write(ctx context.Context, text string) error {
	_, err := laranative.Call(ctx, "Clipboard.WriteText", map[string]any{"text": text})
	return err
}

// Read returns the clipboard's text, or "" when it has none.
func Read(ctx context.Context) (string, error) {
	answer, err := laranative.Call(ctx, "Clipboard.ReadText", map[string]any{})
	if err != nil {
		return "", err
	}
	var read struct {
		Text string `json:"text"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &read); err != nil {
			return "", &laranative.UnexpectedError{Function: "Clipboard.ReadText", Details: err.Error()}
		}
	}
	return read.Text, nil
}
