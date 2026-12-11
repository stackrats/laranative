package laranative_test

import (
	"context"
	"encoding/json"
	"errors"
	"testing"

	laranative "laranative.com/go"
	"laranative.com/go/calendar"
	"laranative.com/go/clipboard"
	"laranative.com/go/contacts"
	"laranative.com/go/file"
	"laranative.com/go/microphone"
	"laranative.com/go/network"
	"laranative.com/go/notifications"
	"laranative.com/go/purchases"
	"laranative.com/go/scanner"
	"laranative.com/go/securestorage"
	"laranative.com/go/share"
)

func TestMalformedBridgeResponsesReturnUnexpectedError(t *testing.T) {
	ctx := context.Background()
	malformed := json.RawMessage(`{not valid json`)

	cases := []struct {
		name     string
		function string
		call     func() error
	}{
		{"clipboard.Read", "Clipboard.ReadText", func() error { _, err := clipboard.Read(ctx); return err }},
		{"notifications.RegisterForPush", "Notifications.RegisterForPush", func() error { _, err := notifications.RegisterForPush(ctx); return err }},
		{"notifications.CanPush", "Notifications.PushConfigured", func() error { _, err := notifications.CanPush(ctx); return err }},
		{"notifications.Pending", "Notifications.Pending", func() error { _, err := notifications.Pending(ctx); return err }},
		{"notifications.IsPermitted", "Notifications.CheckPermissions", func() error { _, err := notifications.IsPermitted(ctx); return err }},
		{"notifications.RequestPermission", "Notifications.RequestPermissions", func() error { _, err := notifications.RequestPermission(ctx); return err }},
		{"file.Move", "File.Move", func() error { return file.Move(ctx, "/a", "/b") }},
		{"file.Copy", "File.Copy", func() error { return file.Copy(ctx, "/a", "/b") }},
		{"file.Pick", "File.Pick", func() error { _, err := file.NewPicker().Pick(ctx); return err }},
		{"microphone.Status", "Microphone.GetStatus", func() error { _, err := microphone.Status(ctx); return err }},
		{"microphone.Level", "Microphone.GetLevel", func() error { _, err := microphone.Level(ctx); return err }},
		{"purchases.Products", "Purchases.Products", func() error { _, err := purchases.Products(ctx, "pro"); return err }},
		{"purchases.Buy", "Purchases.Buy", func() error { _, _, err := purchases.Buy(ctx, "pro"); return err }},
		{"purchases.Owned", "Purchases.Owned", func() error { _, err := purchases.Owned(ctx); return err }},
		{"securestorage.Get", "SecureStorage.Get", func() error { _, _, err := securestorage.Get(ctx, "k"); return err }},
		{"calendar.Add", "Calendar.Add", func() error { _, err := calendar.NewEvent("Test").Add(ctx); return err }},
		{"contacts.PhoneNumber", "Contacts.Pick", func() error { _, _, err := contacts.PhoneNumber(ctx); return err }},
		{"share.URL", "Share.Url", func() error { return share.URL(ctx, "t", "b", "https://example.com") }},
		{"share.File", "Share.File", func() error { return share.File(ctx, "t", "b", "/a") }},
		{"scanner.Scan", "Scanner.CheckPermissions", func() error { _, err := scanner.Scan(ctx); return err }},
		{"network.GetStatus", "Network.Status", func() error { _, err := network.GetStatus(ctx); return err }},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			phone.mu.Lock()
			phone.answers = map[string]json.RawMessage{tc.function: malformed}
			phone.calls = nil
			phone.mu.Unlock()

			err := tc.call()
			var unexpected *laranative.UnexpectedError
			if !errors.As(err, &unexpected) {
				t.Fatalf("%s: expected *laranative.UnexpectedError, got %v", tc.name, err)
			}
			if unexpected.Function != tc.function {
				t.Fatalf("%s: UnexpectedError.Function = %q, want %q", tc.name, unexpected.Function, tc.function)
			}
		})
	}
}
