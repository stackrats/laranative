// Package geolocation says where the phone is.
package geolocation

import (
	"context"
	"math"
	"time"

	laranative "laranative.com/go"
)

// Position is where the phone is: degrees, metres, metres a second, and the time of the fix in
// milliseconds since 1970.
type Position struct {
	Latitude, Longitude, Accuracy float64
	Altitude, Speed, Heading      *float64
	Timestamp                     uint64
}

// Permissions are whether the app may use the phone's location: "granted", "denied" or "prompt",
// precisely and roughly.
type Permissions struct {
	Location       string  `json:"location"`
	CoarseLocation *string `json:"coarseLocation"`
}

// IsGranted reports whether the app may use the phone's location at all.
func (p Permissions) IsGranted() bool {
	return p.Location == "granted" || (p.CoarseLocation != nil && *p.CoarseLocation == "granted")
}

// CurrentPosition returns where the phone is now, asking for the location first if it must.
func CurrentPosition(ctx context.Context) (Position, error) {
	permissions, err := GetPermissions(ctx)
	if err != nil {
		return Position{}, err
	}
	if !permissions.IsGranted() {
		if permissions, err = RequestPermissions(ctx); err != nil {
			return Position{}, err
		}
	}
	if !permissions.IsGranted() {
		return Position{}, &laranative.Error{
			Function: "Geolocation.GetCurrentPosition",
			Code:     "PERMISSION_DENIED",
			Message:  "the app may not use the phone's location: allow it in the app's settings",
		}
	}
	return Locate(ctx, true)
}

// Locate returns where the phone is, precisely or quickly, without asking for the location.
func Locate(ctx context.Context, highAccuracy bool) (Position, error) {
	return locate(ctx, highAccuracy, 20_000, 0)
}

// RecentPosition returns a fix up to maxAge old, if the phone has one, or a new one.
func RecentPosition(ctx context.Context, maxAge time.Duration) (Position, error) {
	return locate(ctx, true, 5_000, uint64(maxAge.Milliseconds()))
}

func locate(ctx context.Context, highAccuracy bool, timeout, maximumAge uint64) (Position, error) {
	const function = "Geolocation.GetCurrentPosition"
	answer, err := laranative.Call(ctx, function, map[string]any{"enableHighAccuracy": highAccuracy, "timeout": timeout, "maximumAge": maximumAge})
	if err != nil {
		return Position{}, err
	}
	type fix struct {
		Timestamp *uint64 `json:"timestamp"`
		Coords    *struct {
			Latitude  *float64 `json:"latitude"`
			Longitude *float64 `json:"longitude"`
			Accuracy  *float64 `json:"accuracy"`
			Altitude  *float64 `json:"altitude"`
			Speed     *float64 `json:"speed"`
			Heading   *float64 `json:"heading"`
		} `json:"coords"`
	}
	found, err := laranative.Decode[fix](function, answer)
	if err != nil {
		return Position{}, err
	}
	if found.Timestamp == nil || found.Coords == nil || found.Coords.Latitude == nil || found.Coords.Longitude == nil || found.Coords.Accuracy == nil {
		return Position{}, &laranative.UnexpectedError{Function: function, Details: "a fix needs a timestamp, a latitude, a longitude and an accuracy"}
	}
	c := found.Coords
	return Position{
		Latitude: *c.Latitude, Longitude: *c.Longitude, Accuracy: *c.Accuracy,
		Altitude: c.Altitude, Speed: c.Speed, Heading: c.Heading, Timestamp: *found.Timestamp,
	}, nil
}

// GetPermissions returns whether the app may use the phone's location.
func GetPermissions(ctx context.Context) (Permissions, error) {
	answer, err := laranative.Call(ctx, "Geolocation.CheckPermissions", map[string]any{})
	if err != nil {
		return Permissions{}, err
	}
	return laranative.Decode[Permissions]("Geolocation.CheckPermissions", answer)
}

// RequestPermissions asks the owner for the location.
func RequestPermissions(ctx context.Context) (Permissions, error) {
	answer, err := laranative.Call(ctx, "Geolocation.RequestPermissions", map[string]any{"permissions": []string{"location", "coarseLocation"}})
	if err != nil {
		return Permissions{}, err
	}
	return laranative.Decode[Permissions]("Geolocation.RequestPermissions", answer)
}

// Distance is how far apart two places are, as latitude and longitude in degrees, in metres.
func Distance(from, to [2]float64) float64 {
	const earthRadius = 6_371_000.0
	latitudeA, latitudeB := radians(from[0]), radians(to[0])
	halfLatitude := radians(to[0]-from[0]) / 2
	halfLongitude := radians(to[1]-from[1]) / 2
	a := math.Pow(math.Sin(halfLatitude), 2) + math.Cos(latitudeA)*math.Cos(latitudeB)*math.Pow(math.Sin(halfLongitude), 2)
	return 2 * earthRadius * math.Atan2(math.Sqrt(a), math.Sqrt(1-a))
}

// Bearing is the direction from one place to another, in degrees clockwise from north.
func Bearing(from, to [2]float64) float64 {
	latitudeA, latitudeB := radians(from[0]), radians(to[0])
	longitude := radians(to[1] - from[1])
	y := math.Sin(longitude) * math.Cos(latitudeB)
	x := math.Cos(latitudeA)*math.Sin(latitudeB) - math.Sin(latitudeA)*math.Cos(latitudeB)*math.Cos(longitude)
	return math.Mod(math.Atan2(y, x)*180/math.Pi+360, 360)
}

func radians(degrees float64) float64 { return degrees * math.Pi / 180 }
