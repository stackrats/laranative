// Package geolocation says where the phone is, and where it goes while the app's open.
package geolocation

import (
	"context"
	"encoding/json"
	"math"
	"time"

	laranative "laranative.com/go"
)

// Moved is the event of the phone moving, while the app follows it with a [Watch]: [MovedOf] says
// where to.
const Moved = `LaraNative\Geolocation\Moved`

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
	if err := allowed(ctx, "Geolocation.GetCurrentPosition"); err != nil {
		return Position{}, err
	}
	return Locate(ctx, true)
}

// allowed asks for the phone's location for function, if it hasn't been.
func allowed(ctx context.Context, function string) error {
	permissions, err := GetPermissions(ctx)
	if err != nil {
		return err
	}
	if !permissions.IsGranted() {
		if permissions, err = RequestPermissions(ctx); err != nil {
			return err
		}
	}
	if !permissions.IsGranted() {
		return &laranative.Error{
			Function: function,
			Code:     "PERMISSION_DENIED",
			Message:  "the app may not use the phone's location: allow it in the app's settings",
		}
	}
	return nil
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
	found, err := laranative.Decode[fix](function, answer)
	if err != nil {
		return Position{}, err
	}
	position, ok := found.position()
	if !ok {
		return Position{}, &laranative.UnexpectedError{Function: function, Details: "a fix needs a timestamp, a latitude, a longitude and an accuracy"}
	}
	return position, nil
}

// fix is a position as the phone says it, in an answer or an event.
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

func (f fix) position() (Position, bool) {
	c := f.Coords
	if f.Timestamp == nil || c == nil || c.Latitude == nil || c.Longitude == nil || c.Accuracy == nil {
		return Position{}, false
	}
	return Position{
		Latitude: *c.Latitude, Longitude: *c.Longitude, Accuracy: *c.Accuracy,
		Altitude: c.Altitude, Speed: c.Speed, Heading: c.Heading, Timestamp: *f.Timestamp,
	}, true
}

// Watch is how to follow the phone as it moves, which [NewWatch] makes.
type Watch struct {
	highAccuracy bool
	distance     float64
	interval     time.Duration
}

// NewWatch follows the phone as it moves, once it's [Watch.Start]ed: by default to within metres,
// and each time it's gone 10 metres. Each move sends the app's listeners [Moved].
//
// It's followed while the app's open, not in the background: leaving the app rests it, and coming
// back goes on. It stops with [StopWatching], or when the app closes. One watch runs at a time:
// starting another takes its place.
func NewWatch() Watch { return Watch{highAccuracy: true, distance: 10, interval: time.Second} }

// Distance says so each time it's gone this many metres; 0 for every position the phone has.
func (w Watch) Distance(metres float64) Watch { w.distance = metres; return w }

// Interval says so no more often than this: every second, unless this says.
func (w Watch) Interval(interval time.Duration) Watch { w.interval = interval; return w }

// HighAccuracy is whether to use GPS, as it does by itself; false for the network's estimate, to
// within a street or so, which uses less battery.
func (w Watch) HighAccuracy(highAccuracy bool) Watch { w.highAccuracy = highAccuracy; return w }

// Start starts following the phone, asking for the location first if it must.
func (w Watch) Start(ctx context.Context) error {
	const function = "Geolocation.Watch"
	if err := allowed(ctx, function); err != nil {
		return err
	}
	_, err := laranative.Call(ctx, function, map[string]any{
		"enableHighAccuracy": w.highAccuracy, "distance": w.distance, "interval": max(w.interval, 0).Milliseconds(),
	})
	return err
}

// StopWatching stops following the phone. When it isn't followed, that's no failure.
func StopWatching(ctx context.Context) error {
	_, err := laranative.Call(ctx, "Geolocation.StopWatching", map[string]any{})
	return err
}

// MovedOf says where the phone is now, when event is it moving.
func MovedOf(event laranative.NativeEvent) (Position, bool) {
	if !event.Is(Moved) {
		return Position{}, false
	}
	var found fix
	if json.Unmarshal(event.Payload, &found) != nil {
		return Position{}, false
	}
	return found.position()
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
