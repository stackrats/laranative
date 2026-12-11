// Package scanner reads QR codes and barcodes with the camera.
package scanner

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"strings"

	laranative "laranative.com/go"
)

// Code is what a code says, and its format, such as "QR_CODE".
type Code struct {
	Content string `json:"content"`
	Format  string `json:"format"`
}

// Scan reads a code with the camera, asking for it first if it must. It's nil when the owner
// refused the camera or cancelled.
func Scan(ctx context.Context) (*Code, error) {
	camera, err := state(ctx, "Scanner.CheckPermissions")
	if err != nil {
		return nil, err
	}
	if camera != "granted" {
		if camera, err = state(ctx, "Scanner.RequestPermissions"); err != nil {
			return nil, err
		}
	}
	if camera != "granted" {
		return nil, nil
	}
	answer, err := laranative.Call(ctx, "Scanner.Scan", map[string]any{"windowed": false})
	var failed *laranative.Error
	if errors.As(err, &failed) && strings.Contains(strings.ToLower(failed.Message), "cancel") {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	code, err := laranative.Decode[Code]("Scanner.Scan", answer)
	if err != nil {
		return nil, err
	}
	return &code, nil
}

// Cancel closes the scanner.
func Cancel(ctx context.Context) error {
	_, err := laranative.Call(ctx, "Scanner.Cancel", map[string]any{})
	return err
}

func state(ctx context.Context, function string) (string, error) {
	answer, err := laranative.Call(ctx, function, map[string]any{})
	if err != nil {
		return "", err
	}
	var result struct {
		Camera string `json:"camera"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return "", &laranative.UnexpectedError{Function: function, Details: err.Error()}
		}
	}
	return result.Camera, nil
}
