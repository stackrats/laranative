// Package file picks files with the phone's own picker, shows them in its own viewer, and moves and
// copies files in the app's storage, such as a photo the camera took.
package file

import (
	"bytes"
	"context"
	"encoding/json"

	laranative "laranative.com/go"
)

// Open shows the file at path, such as a PDF the app made: on Android in the owner's app for that
// kind of file, and on iOS in the system's own viewer, over the app, where it can be shared and
// printed too. The file is one the app keeps: in storage/app, in its temporary folder, or one
// the owner picked. It fails with the code UNAVAILABLE when nothing on the phone opens that kind of
// file: offer share.File then.
func Open(ctx context.Context, path string) error {
	_, err := laranative.Call(ctx, "File.Open", map[string]any{"path": path})
	return err
}

// Move moves the file at from to to.
func Move(ctx context.Context, from, to string) error {
	return checked(ctx, "File.Move", from, to)
}

// Copy copies the file at from to to.
func Copy(ctx context.Context, from, to string) error {
	return checked(ctx, "File.Copy", from, to)
}

func checked(ctx context.Context, function, from, to string) error {
	answer, err := laranative.Call(ctx, function, map[string]any{"from": from, "to": to})
	if err != nil {
		return err
	}
	var result struct {
		Success *bool   `json:"success"`
		Error   *string `json:"error"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return &laranative.UnexpectedError{Function: function, Details: err.Error()}
		}
	}
	if result.Success != nil && !*result.Success {
		message := "it failed"
		if result.Error != nil {
			message = *result.Error
		}
		return &laranative.Error{Function: function, Code: "FILE_FAILED", Message: message}
	}
	return nil
}

// Picked is a file the owner picked, copied into the app's storage, which it's the app's to keep.
type Picked struct {
	Path     string `json:"path"`
	Name     string `json:"name"`
	MimeType string `json:"mime_type"`
	Size     int64  `json:"size"`
}

// Picker is the phone's own file picker, which [NewPicker] makes.
type Picker struct {
	types    []string
	multiple bool
}

// NewPicker is the phone's file picker, for any kind of file unless [Picker.Types] says.
func NewPicker() Picker { return Picker{} }

// Types limits it to these kinds, as MIME types: "application/pdf", or "image/*" for any image.
func (p Picker) Types(types ...string) Picker { p.types = append([]string{}, types...); return p }

// Multiple lets the owner pick as many as they like.
func (p Picker) Multiple() Picker { p.multiple = true; return p }

// Pick asks, and waits for the owner to pick: none, when they don't.
func (p Picker) Pick(ctx context.Context) ([]Picked, error) {
	types := append([]string{}, p.types...)
	answer, err := laranative.Call(ctx, "File.Pick", map[string]any{"types": types, "multiple": p.multiple})
	if err != nil {
		return nil, err
	}
	var result struct {
		Files []Picked `json:"files"`
	}
	if len(bytes.TrimSpace(answer)) > 0 {
		if err := json.Unmarshal(answer, &result); err != nil {
			return nil, &laranative.UnexpectedError{Function: "File.Pick", Details: err.Error()}
		}
	}
	return result.Files, nil
}
