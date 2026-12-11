// Package share opens the system's share sheet, for links, text and files.
package share

import (
	"bytes"
	"context"
	"encoding/json"

	laranative "laranative.com/go"
)

// URL shares a link, with a title and text; with no link (""), just the text. It fails when
// there's nothing to share: no link and no text.
func URL(ctx context.Context, title, text, url string) error {
	answer, err := laranative.Call(ctx, "Share.Url", map[string]any{"title": title, "text": text, "url": url})
	if err != nil {
		return err
	}
	return shared("Share.Url", answer)
}

// File shares the file at path, with a title and message.
func File(ctx context.Context, title, message, path string) error {
	answer, err := laranative.Call(ctx, "Share.File", map[string]any{"title": title, "message": message, "filePath": path})
	if err != nil {
		return err
	}
	return shared("Share.File", answer)
}

// shared reads the share sheet's answer: an error when it didn't open.
func shared(function string, answer json.RawMessage) error {
	var result struct {
		Error *string `json:"error"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return &laranative.UnexpectedError{Function: function, Details: err.Error()}
		}
	}
	if result.Error != nil {
		return &laranative.Error{Function: function, Code: "SHARE_FAILED", Message: *result.Error}
	}
	return nil
}
