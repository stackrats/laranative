// Package securestorage keeps secrets encrypted by the device: the Android Keystore and the iOS
// Keychain.
package securestorage

import (
	"bytes"
	"context"
	"encoding/json"

	laranative "laranative.com/go"
)

// Set keeps value under key.
func Set(ctx context.Context, key, value string) error {
	_, err := laranative.Call(ctx, "SecureStorage.Set", map[string]any{"key": key, "value": value})
	return err
}

// Get returns what's kept under key, and whether there is any.
func Get(ctx context.Context, key string) (string, bool, error) {
	answer, err := laranative.Call(ctx, "SecureStorage.Get", map[string]any{"key": key})
	if err != nil {
		return "", false, err
	}
	var result struct {
		Value *string `json:"value"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return "", false, &laranative.UnexpectedError{Function: "SecureStorage.Get", Details: err.Error()}
		}
	}
	if result.Value == nil {
		return "", false, nil
	}
	return *result.Value, true, nil
}

// Delete forgets what's kept under key.
func Delete(ctx context.Context, key string) error {
	_, err := laranative.Call(ctx, "SecureStorage.Delete", map[string]any{"key": key})
	return err
}
