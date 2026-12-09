// Package camera takes photos and videos, and picks them from the phone's library. What's taken or
// picked comes as an event, [PhotoTaken], [VideoRecorded] or [MediaSelected], which [MediaOf]
// reads.
package camera

import (
	"context"
	"encoding/json"

	laranative "laranative.com/go"
)

const (
	PhotoTaken       = `LaraNative\Camera\PhotoTaken`
	VideoRecorded    = `LaraNative\Camera\VideoRecorded`
	MediaSelected    = `LaraNative\Camera\MediaSelected`
	PhotoCancelled   = `LaraNative\Camera\PhotoCancelled`
	VideoCancelled   = `LaraNative\Camera\VideoCancelled`
	PermissionDenied = `LaraNative\Camera\PermissionDenied`
)

// Media is a photo or video in the app's storage, with what the phone knows of it.
type Media struct {
	Path      string
	MimeType  *string
	ID        *string
	TakenAt   *string
	Latitude  *float64
	Longitude *float64
}

type media struct {
	Path      string   `json:"path"`
	MimeType  *string  `json:"mimeType"`
	ID        *string  `json:"id"`
	TakenAt   *string  `json:"takenAt"`
	Latitude  *float64 `json:"latitude"`
	Longitude *float64 `json:"longitude"`
}

func (m media) of(id *string) (Media, bool) {
	if m.Path == "" {
		return Media{}, false
	}
	if m.ID == nil {
		m.ID = id
	}
	return Media{Path: m.Path, MimeType: m.MimeType, ID: m.ID, TakenAt: m.TakenAt, Latitude: m.Latitude, Longitude: m.Longitude}, true
}

// MediaOf returns the photos and videos event brings: one taken, or those picked.
func MediaOf(event laranative.NativeEvent) []Media {
	var payload struct {
		media
		Files *[]media `json:"files"`
	}
	_ = json.Unmarshal(event.Payload, &payload)
	found := []Media{}
	if payload.Files == nil {
		if m, ok := payload.media.of(payload.ID); ok {
			found = append(found, m)
		}
		return found
	}
	for _, file := range *payload.Files {
		if m, ok := file.of(payload.ID); ok {
			found = append(found, m)
		}
	}
	return found
}

// TakePhoto opens the camera for a photo, which comes as [PhotoTaken] with id.
func TakePhoto(ctx context.Context, id string) error {
	_, err := laranative.Call(ctx, "Camera.GetPhoto", map[string]any{"id": id, "event": PhotoTaken})
	return err
}

// RecordVideo opens the camera for a video of up to maxSeconds, or as long as the owner likes
// when it's 0. It comes as [VideoRecorded] with id.
func RecordVideo(ctx context.Context, id string, maxSeconds int) error {
	var limit any
	if maxSeconds > 0 {
		limit = maxSeconds
	}
	_, err := laranative.Call(ctx, "Camera.RecordVideo", map[string]any{"id": id, "event": VideoRecorded, "maxDuration": limit})
	return err
}

// Kind is what may be picked.
type Kind string

const (
	Images Kind = "image"
	Videos Kind = "video"
	All    Kind = "all"
)

// Pick opens the phone's library to pick up to max photos or videos, which come as
// [MediaSelected] with id.
func Pick(ctx context.Context, id string, kind Kind, max int) error {
	_, err := laranative.Call(ctx, "Camera.PickMedia", map[string]any{
		"id": id, "event": MediaSelected, "mediaType": string(kind), "multiple": max > 1, "maxItems": max,
	})
	return err
}
