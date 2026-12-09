// Package clipboard copies and pastes text.
package clipboard

import (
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
	_ = json.Unmarshal(answer, &read)
	return read.Text, nil
}
