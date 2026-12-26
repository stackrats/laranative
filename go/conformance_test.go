package laranative_test

// The conformance suite, as for every language's API: `conformance/` at the repository's root
// says what each case calls on the phone, given the phone's answers, and returns; what event
// helpers and links make of their input; and the JSON of native screens. Laravel Rust's API writes
// the files (crates/laranative/tests/conformance.rs); LaraNative for Go has to do the same.

import (
	"context"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"sync"
	"testing"
	"time"

	laranative "laranative.com/go"
	"laranative.com/go/audio"
	"laranative.com/go/background"
	"laranative.com/go/biometrics"
	"laranative.com/go/browser"
	"laranative.com/go/calendar"
	"laranative.com/go/camera"
	"laranative.com/go/clipboard"
	"laranative.com/go/contacts"
	"laranative.com/go/device"
	"laranative.com/go/dialog"
	"laranative.com/go/file"
	"laranative.com/go/geolocation"
	"laranative.com/go/haptics"
	"laranative.com/go/links"
	"laranative.com/go/microphone"
	"laranative.com/go/network"
	"laranative.com/go/notifications"
	"laranative.com/go/photos"
	"laranative.com/go/purchases"
	"laranative.com/go/review"
	"laranative.com/go/scanner"
	"laranative.com/go/securestorage"
	"laranative.com/go/share"
	"laranative.com/go/system"
	v "laranative.com/go/view"
)

// recorder is the phone: it notes each call and gives the case's answers.
type recorder struct {
	mu      sync.Mutex
	answers map[string]json.RawMessage
	calls   []any
}

func (r *recorder) Call(_ context.Context, function string, parameters json.RawMessage) (json.RawMessage, error) {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.calls = append(r.calls, map[string]any{"function": function, "parameters": decode(parameters)})
	answer, ok := r.answers[function]
	if !ok {
		return json.RawMessage(`{}`), nil
	}
	var failure struct {
		Error *struct {
			Code    string `json:"code"`
			Message string `json:"message"`
		} `json:"error"`
	}
	if json.Unmarshal(answer, &failure) == nil && failure.Error != nil {
		return nil, &laranative.Error{Function: function, Code: failure.Error.Code, Message: failure.Error.Message}
	}
	return answer, nil
}

var phone = &recorder{}

func init() { laranative.Install(phone) }

// unit and value turn a case's outcome into what the files keep.
func unit(err error) any {
	if err != nil {
		return failure(err)
	}
	return nil
}

func value[T any](result T, err error, toJSON func(T) any) any {
	if err != nil {
		return failure(err)
	}
	return toJSON(result)
}

func failure(err error) any {
	var native *laranative.Error
	var unexpected *laranative.UnexpectedError
	switch {
	case errors.Is(err, laranative.ErrUnavailable):
		return map[string]any{"error": map[string]any{"kind": "unavailable"}}
	case errors.As(err, &native):
		return map[string]any{"error": map[string]any{"kind": "native", "function": native.Function, "code": native.Code, "message": native.Message}}
	case errors.As(err, &unexpected):
		return map[string]any{"error": map[string]any{"kind": "unexpected", "function": unexpected.Function}}
	}
	return map[string]any{"error": map[string]any{"kind": "other", "message": err.Error()}}
}

func optional[T any](value T, ok bool) any {
	if !ok {
		return nil
	}
	return value
}

func text(value string) any {
	if value == "" {
		return nil
	}
	return value
}

func position(p geolocation.Position) any {
	return map[string]any{
		"latitude": p.Latitude, "longitude": p.Longitude, "accuracy": p.Accuracy,
		"altitude": p.Altitude, "speed": p.Speed, "heading": p.Heading, "timestamp": p.Timestamp,
	}
}

func permissions(p geolocation.Permissions) any {
	return map[string]any{"location": p.Location, "coarse_location": p.CoarseLocation, "is_granted": p.IsGranted()}
}

func code(c *scanner.Code) any {
	if c == nil {
		return nil
	}
	return map[string]any{"content": c.Content, "format": c.Format}
}

func battery(b device.Battery) any {
	return map[string]any{"battery_level": b.Level, "is_charging": b.IsCharging}
}

func status(s network.Status) any {
	return map[string]any{"connected": s.Connected, "kind": s.Kind, "is_expensive": s.IsExpensive, "is_constrained": s.IsConstrained}
}

var calls = map[string]func(context.Context) any{
	"audio.play":             func(ctx context.Context) any { return unit(audio.Play(ctx, "/storage/notes/hello.m4a")) },
	"audio.stop":             func(ctx context.Context) any { return unit(audio.Stop(ctx)) },
	"background.when_online": func(ctx context.Context) any { return unit(background.WhenOnline(ctx)) },
	"biometrics.status": func(ctx context.Context) any {
		s, err := biometrics.GetStatus(ctx)
		return value(s, err, func(s biometrics.Status) any {
			return map[string]any{"is_available": s.IsAvailable, "biometry_type": s.BiometryType, "error": s.Error}
		})
	},
	"biometrics.prompt": func(ctx context.Context) any {
		passed, err := biometrics.NewPrompt("Open the vault").Title("Vault").Subtitle("Your sealed notes").CancelTitle("Not now").AllowDeviceCredential(false).Authenticate(ctx)
		return value(passed, err, func(b bool) any { return b })
	},
	"biometrics.prompt.refused": func(ctx context.Context) any {
		passed, err := biometrics.NewPrompt("Open the vault").Authenticate(ctx)
		return value(passed, err, func(b bool) any { return b })
	},
	"biometrics.prompt.failed": func(ctx context.Context) any {
		passed, err := biometrics.NewPrompt("Open the vault").Authenticate(ctx)
		return value(passed, err, func(b bool) any { return b })
	},
	"browser.open":                  func(ctx context.Context) any { return unit(browser.Open(ctx, "https://laranative.com")) },
	"browser.open_in_app":           func(ctx context.Context) any { return unit(browser.OpenInApp(ctx, "https://laranative.com/docs")) },
	"browser.open_auth":             func(ctx context.Context) any { return unit(browser.OpenAuth(ctx, "https://example.com/oauth")) },
	"camera.take_photo":             func(ctx context.Context) any { return unit(camera.TakePhoto(ctx, "photo-1")) },
	"camera.record_video":           func(ctx context.Context) any { return unit(camera.RecordVideo(ctx, "video-1", 30)) },
	"camera.record_video.unlimited": func(ctx context.Context) any { return unit(camera.RecordVideo(ctx, "video-2", 0)) },
	"camera.pick":                   func(ctx context.Context) any { return unit(camera.Pick(ctx, "pick-1", camera.Images, 5)) },
	"camera.pick.one_video":         func(ctx context.Context) any { return unit(camera.Pick(ctx, "pick-2", camera.Videos, 1)) },
	"camera.pick.all":               func(ctx context.Context) any { return unit(camera.Pick(ctx, "pick-3", camera.All, 3)) },
	"clipboard.write":               func(ctx context.Context) any { return unit(clipboard.Write(ctx, "hello")) },
	"clipboard.read":                func(ctx context.Context) any { t, err := clipboard.Read(ctx); return value(t, err, text) },
	"clipboard.read.empty":          func(ctx context.Context) any { t, err := clipboard.Read(ctx); return value(t, err, text) },
	"device.info": func(ctx context.Context) any {
		info, err := device.GetInfo(ctx)
		return value(info, err, func(i device.Info) any {
			return map[string]any{
				"name": i.Name, "model": i.Model, "platform": i.Platform, "operating_system": i.OperatingSystem,
				"os_version": i.OSVersion, "manufacturer": i.Manufacturer, "is_virtual": i.IsVirtual, "web_view_version": i.WebViewVersion,
			}
		})
	},
	"device.info.error": func(ctx context.Context) any {
		info, err := device.GetInfo(ctx)
		return value(info, err, func(device.Info) any { return nil })
	},
	"device.battery":               func(ctx context.Context) any { b, err := device.GetBattery(ctx); return value(b, err, battery) },
	"device.battery.unknown_level": func(ctx context.Context) any { b, err := device.GetBattery(ctx); return value(b, err, battery) },
	"device.vibrate":               func(ctx context.Context) any { return unit(device.Vibrate(ctx)) },
	"device.flashlight":            func(ctx context.Context) any { return unit(device.Flashlight(ctx, true)) },
	"device.flashlight.none":       func(ctx context.Context) any { return unit(device.Flashlight(ctx, false)) },
	"dialog.toast":                 func(ctx context.Context) any { return unit(dialog.Toast(ctx, "Note saved")) },
	"dialog.alert": func(ctx context.Context) any {
		return unit(dialog.NewAlert("Delete the note?", "It can't be undone.").Button("Cancel").Button("Delete").ID("delete-7").Show(ctx))
	},
	"dialog.alert.plain":    func(ctx context.Context) any { return unit(dialog.NewAlert("Saved", "Your note is safe.").Show(ctx)) },
	"file.open":             func(ctx context.Context) any { return unit(file.Open(ctx, "/data/invoice.pdf")) },
	"file.open.unavailable": func(ctx context.Context) any { return unit(file.Open(ctx, "/data/drawing.dwg")) },
	"file.move":             func(ctx context.Context) any { return unit(file.Move(ctx, "/tmp/a.jpg", "/data/b.jpg")) },
	"file.copy":             func(ctx context.Context) any { return unit(file.Copy(ctx, "/tmp/a.jpg", "/data/b.jpg")) },
	"file.copy.failed":      func(ctx context.Context) any { return unit(file.Copy(ctx, "/tmp/a.jpg", "/data/b.jpg")) },
	"geolocation.current_position": func(ctx context.Context) any {
		p, err := geolocation.CurrentPosition(ctx)
		return value(p, err, position)
	},
	"geolocation.current_position.asks": func(ctx context.Context) any {
		p, err := geolocation.CurrentPosition(ctx)
		return value(p, err, position)
	},
	"geolocation.current_position.denied": func(ctx context.Context) any {
		p, err := geolocation.CurrentPosition(ctx)
		return value(p, err, position)
	},
	"geolocation.position": func(ctx context.Context) any {
		p, err := geolocation.Locate(ctx, false)
		return value(p, err, position)
	},
	"geolocation.recent_position": func(ctx context.Context) any {
		p, err := geolocation.RecentPosition(ctx, time.Minute)
		return value(p, err, position)
	},
	"geolocation.permissions": func(ctx context.Context) any {
		p, err := geolocation.GetPermissions(ctx)
		return value(p, err, permissions)
	},
	"geolocation.request_permissions": func(ctx context.Context) any {
		p, err := geolocation.RequestPermissions(ctx)
		return value(p, err, permissions)
	},
	"geolocation.watch": func(ctx context.Context) any { return unit(geolocation.NewWatch().Start(ctx)) },
	"geolocation.watch.options": func(ctx context.Context) any {
		return unit(geolocation.NewWatch().Distance(25.5).Interval(5 * time.Second).HighAccuracy(false).Start(ctx))
	},
	"geolocation.watch.denied":   func(ctx context.Context) any { return unit(geolocation.NewWatch().Start(ctx)) },
	"geolocation.stop_watching":  func(ctx context.Context) any { return unit(geolocation.StopWatching(ctx)) },
	"haptics.impact":             func(ctx context.Context) any { return unit(haptics.Impact(ctx, haptics.Heavy)) },
	"haptics.impact.soft":        func(ctx context.Context) any { return unit(haptics.Impact(ctx, haptics.Soft)) },
	"haptics.feedback":           func(ctx context.Context) any { return unit(haptics.Feedback(ctx, haptics.Warning)) },
	"haptics.selection":          func(ctx context.Context) any { return unit(haptics.Selection(ctx)) },
	"haptics.vibrate":            func(ctx context.Context) any { return unit(haptics.Vibrate(ctx, 200)) },
	"microphone.start":           func(ctx context.Context) any { return unit(microphone.Start(ctx, "memo-1", 60)) },
	"microphone.start.unlimited": func(ctx context.Context) any { return unit(microphone.Start(ctx, "memo-2", 0)) },
	"microphone.stop":            func(ctx context.Context) any { return unit(microphone.Stop(ctx)) },
	"microphone.pause":           func(ctx context.Context) any { return unit(microphone.Pause(ctx)) },
	"microphone.resume":          func(ctx context.Context) any { return unit(microphone.Resume(ctx)) },
	"microphone.status": func(ctx context.Context) any {
		s, err := microphone.Status(ctx)
		return value(s, err, func(s string) any { return s })
	},
	"microphone.status.unknown": func(ctx context.Context) any {
		s, err := microphone.Status(ctx)
		return value(s, err, func(s string) any { return s })
	},
	"microphone.level": func(ctx context.Context) any {
		l, err := microphone.Level(ctx)
		return value(l, err, func(l float64) any { return l })
	},
	"network.status":       func(ctx context.Context) any { s, err := network.GetStatus(ctx); return value(s, err, status) },
	"network.status.empty": func(ctx context.Context) any { s, err := network.GetStatus(ctx); return value(s, err, status) },
	"notifications.register_for_push": func(ctx context.Context) any {
		t, err := notifications.RegisterForPush(ctx)
		return value(t, err, func(t string) any { return t })
	},
	"notifications.register_for_push.no_token": func(ctx context.Context) any {
		t, err := notifications.RegisterForPush(ctx)
		return value(t, err, func(t string) any { return t })
	},
	"notifications.can_push": func(ctx context.Context) any {
		c, err := notifications.CanPush(ctx)
		return value(c, err, func(c bool) any { return c })
	},
	"notifications.unregister_for_push": func(ctx context.Context) any { return unit(notifications.UnregisterForPush(ctx)) },
	"notifications.show": func(ctx context.Context) any {
		return unit(notifications.NewNotification(7, "Water the plants").Body("The ferns are thirsty").
			At(time.UnixMilli(1_893_456_000_250)).Extra(map[string]any{"url": "/plants"}).Show(ctx))
	},
	"notifications.show.now":    func(ctx context.Context) any { return unit(notifications.NewNotification(8, "Saved").Show(ctx)) },
	"notifications.show.asks":   func(ctx context.Context) any { return unit(notifications.NewNotification(9, "Hello").Show(ctx)) },
	"notifications.show.denied": func(ctx context.Context) any { return unit(notifications.NewNotification(10, "Hello").Show(ctx)) },
	"notifications.show.daily": func(ctx context.Context) any {
		return unit(notifications.NewNotification(11, "Write a few lines").Daily(20, 30).Show(ctx))
	},
	"notifications.show.weekly": func(ctx context.Context) any {
		return unit(notifications.NewNotification(12, "Put the bins out").Weekly(time.Sunday, 19, 0).Show(ctx))
	},
	"notifications.cancel": func(ctx context.Context) any { return unit(notifications.Cancel(ctx, 1, 2)) },
	"notifications.pending": func(ctx context.Context) any {
		p, err := notifications.Pending(ctx)
		return value(p, err, func(p []json.RawMessage) any { return p })
	},
	"notifications.is_permitted": func(ctx context.Context) any {
		p, err := notifications.IsPermitted(ctx)
		return value(p, err, func(p bool) any { return p })
	},
	"notifications.request_permission": func(ctx context.Context) any {
		p, err := notifications.RequestPermission(ctx)
		return value(p, err, func(p bool) any { return p })
	},
	"scanner.scan":           func(ctx context.Context) any { c, err := scanner.Scan(ctx); return value(c, err, code) },
	"scanner.scan.asks":      func(ctx context.Context) any { c, err := scanner.Scan(ctx); return value(c, err, code) },
	"scanner.scan.denied":    func(ctx context.Context) any { c, err := scanner.Scan(ctx); return value(c, err, code) },
	"scanner.scan.cancelled": func(ctx context.Context) any { c, err := scanner.Scan(ctx); return value(c, err, code) },
	"scanner.cancel":         func(ctx context.Context) any { return unit(scanner.Cancel(ctx)) },
	"secure_storage.set":     func(ctx context.Context) any { return unit(securestorage.Set(ctx, "vault-key", "s3cret")) },
	"secure_storage.get": func(ctx context.Context) any {
		s, ok, err := securestorage.Get(ctx, "vault-key")
		return value(s, err, func(s string) any { return optional(s, ok) })
	},
	"secure_storage.get.missing": func(ctx context.Context) any {
		s, ok, err := securestorage.Get(ctx, "vault-key")
		return value(s, err, func(s string) any { return optional(s, ok) })
	},
	"secure_storage.delete": func(ctx context.Context) any { return unit(securestorage.Delete(ctx, "vault-key")) },
	"share.url": func(ctx context.Context) any {
		return unit(share.URL(ctx, "Waypoint", "The lookout", "https://laranative.com/w/1"))
	},
	"share.url.text": func(ctx context.Context) any {
		return unit(share.URL(ctx, "Waypoint", "The lookout", ""))
	},
	"share.url.failed": func(ctx context.Context) any {
		return unit(share.URL(ctx, "", "", ""))
	},
	"share.file": func(ctx context.Context) any {
		return unit(share.File(ctx, "Photo", "From the lookout", "/data/p.jpg"))
	},
	"share.file.failed": func(ctx context.Context) any {
		return unit(share.File(ctx, "Photo", "From the lookout", "/data/p.jpg"))
	},
	"system.open_app_settings": func(ctx context.Context) any { return unit(system.OpenAppSettings(ctx)) },
	"system.keep_awake":        func(ctx context.Context) any { return unit(system.KeepAwake(ctx, true)) },
	"system.lock_orientation": func(ctx context.Context) any {
		return unit(system.LockOrientation(ctx, system.Portrait))
	},
	"system.privacy_screen": func(ctx context.Context) any { return unit(system.PrivacyScreen(ctx, true)) },
	"file.pick": func(ctx context.Context) any {
		files, err := file.NewPicker().Types("application/pdf").Multiple().Pick(ctx)
		return value(files, err, func(files []file.Picked) any {
			out := []any{}
			for _, f := range files {
				out = append(out, map[string]any{"path": f.Path, "name": f.Name, "mime_type": f.MimeType, "size": f.Size})
			}
			return out
		})
	},
	"file.pick.none": func(ctx context.Context) any {
		files, err := file.NewPicker().Pick(ctx)
		return value(files, err, func(files []file.Picked) any { return len(files) })
	},
	"contacts.phone_number": func(ctx context.Context) any {
		picked, ok, err := contacts.PhoneNumber(ctx)
		return value(picked, err, func(picked contacts.Picked) any {
			if !ok {
				return nil
			}
			return map[string]any{"name": picked.Name, "value": picked.Value}
		})
	},
	"contacts.email.none": func(ctx context.Context) any {
		picked, ok, err := contacts.Email(ctx)
		return value(picked, err, func(picked contacts.Picked) any { return optional(picked.Value, ok) })
	},
	"calendar.add": func(ctx context.Context) any {
		outcome, err := calendar.NewEvent("The finale").Starts(time.Unix(1_765_000_000, 0)).Location("The park").Notes("Bring water").Add(ctx)
		return value(outcome, err, func(outcome calendar.Outcome) any { return string(outcome) })
	},
	"calendar.add.all_day": func(ctx context.Context) any {
		outcome, err := calendar.NewEvent("Quest day").Starts(time.Unix(1_765_000_000, 0)).Ends(time.Unix(1_765_086_400, 0)).AllDay().Add(ctx)
		return value(outcome, err, func(outcome calendar.Outcome) any { return string(outcome) })
	},
	"calendar.add.cancelled": func(ctx context.Context) any {
		outcome, err := calendar.NewEvent("Quest day").Starts(time.Unix(1_765_000_000, 0)).Add(ctx)
		return value(outcome, err, func(outcome calendar.Outcome) any { return string(outcome) })
	},
	"calendar.add.no_outcome": func(ctx context.Context) any {
		outcome, err := calendar.NewEvent("Quest day").Starts(time.Unix(1_765_000_000, 0)).Add(ctx)
		return value(outcome, err, func(outcome calendar.Outcome) any { return string(outcome) })
	},
	"notifications.set_badge": func(ctx context.Context) any { return unit(notifications.SetBadge(ctx, 3)) },
	"review.request":          func(ctx context.Context) any { return unit(review.Request(ctx)) },
	"photos.save":             func(ctx context.Context) any { return unit(photos.Save(ctx, "/data/files/photo.jpg")) },
	"purchases.products": func(ctx context.Context) any {
		products, err := purchases.Products(ctx, "premium", "coins")
		return value(products, err, func(products []purchases.Product) any {
			out := []any{}
			for _, p := range products {
				out = append(out, map[string]any{"id": p.ID, "title": p.Title, "description": p.Description, "price": p.Price})
			}
			return out
		})
	},
	"purchases.buy": func(ctx context.Context) any {
		bought, ok, err := purchases.Buy(ctx, "premium")
		return value(bought, err, func(p purchases.Purchase) any {
			if !ok {
				return nil
			}
			return map[string]any{"product": p.Product, "id": p.ID, "token": p.Token, "purchased": p.IsPurchased()}
		})
	},
	"purchases.buy.cancelled": func(ctx context.Context) any {
		_, ok, err := purchases.Buy(ctx, "premium")
		return value(ok, err, func(ok bool) any { return ok })
	},
	"purchases.finish": func(ctx context.Context) any {
		bought, ok, err := purchases.Buy(ctx, "coins")
		if err != nil || !ok {
			return unit(err)
		}
		return unit(purchases.Finish(ctx, bought, true))
	},
	"purchases.owned": func(ctx context.Context) any {
		owned, err := purchases.Owned(ctx)
		return value(owned, err, func(owned []purchases.Purchase) any {
			out := []any{}
			for _, p := range owned {
				out = append(out, map[string]any{"product": p.Product, "purchased": p.IsPurchased()})
			}
			return out
		})
	},
}

func media(event laranative.NativeEvent) any {
	found := []any{}
	for _, m := range camera.MediaOf(event) {
		found = append(found, map[string]any{
			"path": m.Path, "mime_type": m.MimeType, "id": m.ID, "taken_at": m.TakenAt, "latitude": m.Latitude, "longitude": m.Longitude,
		})
	}
	return found
}

func tap(event laranative.NativeEvent) any {
	t, ok := notifications.TapOf(event)
	if !ok {
		return nil
	}
	return map[string]any{"id": t.ID, "data": t.Data}
}

func push(event laranative.NativeEvent) any {
	p, ok := notifications.PushOf(event)
	if !ok {
		return nil
	}
	return map[string]any{"title": p.Title, "body": p.Body, "data": p.Data}
}

func resumed(event laranative.NativeEvent) any {
	away, ok := system.ResumedOf(event)
	return optional(away.Seconds(), ok)
}

func moved(event laranative.NativeEvent) any {
	p, ok := geolocation.MovedOf(event)
	return optional(position(p), ok)
}

var events = map[string]func(laranative.NativeEvent) any{
	"camera.media.photo": media,
	"camera.media.files": media,
	"camera.media.empty": media,
	"dialog.button_pressed": func(e laranative.NativeEvent) any {
		index, hasIndex := e.Integer("index")
		id, hasID := e.Text("id")
		return map[string]any{"is": e.Is(dialog.ButtonPressed), "index": optional(index, hasIndex), "id": optional(id, hasID)}
	},
	"notifications.tapped":             tap,
	"notifications.tapped.no_id":       tap,
	"notifications.tapped.other_event": tap,
	"notifications.push":               push,
	"notifications.push.other_event":   push,
	"network.came_online":              func(e laranative.NativeEvent) any { return network.CameOnline(e) },
	"network.came_online.offline":      func(e laranative.NativeEvent) any { return network.CameOnline(e) },
	"background.is_run":                func(e laranative.NativeEvent) any { return background.IsRun(e) },
	"background.is_run.other_event":    func(e laranative.NativeEvent) any { return background.IsRun(e) },
	"system.resumed":                   resumed,
	"system.resumed.other_event":       resumed,
	"geolocation.moved":                moved,
	"geolocation.moved.unreadable":     moved,
	"geolocation.moved.other_event":    moved,
}

func associations(input map[string]any) links.Associations {
	field := func(key string) string { s, _ := input[key].(string); return s }
	return links.Associations{AndroidPackage: field("android_package"), AndroidFingerprints: field("android_fingerprints"), IOSAppIDs: field("ios_app_ids"), IOSPaths: field("ios_paths")}
}

func place(input map[string]any, key string) [2]float64 {
	pair := input[key].([]any)
	return [2]float64{pair[0].(float64), pair[1].(float64)}
}

func wellKnown(found any, _ bool) any {
	if found == nil {
		return nil
	}
	return found
}

var functions = map[string]func(map[string]any) any{
	"geolocation.distance":     func(in map[string]any) any { return geolocation.Distance(place(in, "from"), place(in, "to")) },
	"geolocation.bearing":      func(in map[string]any) any { return geolocation.Bearing(place(in, "from"), place(in, "to")) },
	"geolocation.bearing.east": func(in map[string]any) any { return geolocation.Bearing(place(in, "from"), place(in, "to")) },
	"links.asset_links":        func(in map[string]any) any { return wellKnown(associations(in).AssetLinks()) },
	"links.apple_app_site_association": func(in map[string]any) any {
		return wellKnown(associations(in).AppleAppSiteAssociation())
	},
	"links.apple_app_site_association.paths": func(in map[string]any) any {
		return wellKnown(associations(in).AppleAppSiteAssociation())
	},
	"links.asset_links.unset": func(in map[string]any) any { return wellKnown(associations(in).AssetLinks()) },
	"links.apple_app_site_association.unset": func(in map[string]any) any {
		return wellKnown(associations(in).AppleAppSiteAssociation())
	},
}

var screens = map[string]func() v.Screen{
	"places": func() v.Screen {
		return v.NewScreen("Places").
			Action("add", "Drop a waypoint", v.Submit("/waypoints")).
			Refreshable().
			Child(v.Text("Where you've been.").Muted()).
			Child(v.Section(
				v.Item("The waterfall").Subtitle("1.2 km north").On(v.Visit("/waypoints/1")),
				v.Item("The lookout").Subtitle("3 km east").On(v.Visit("/waypoints/2")),
			).Title("Nearby"))
	},
	"every_option": func() v.Screen {
		return v.NewScreen("Everything").
			Action("share", "Share", v.Open("https://laranative.com")).
			Floating("add", "Add", v.Visit("/new").Push()).
			ReloadOn(network.Changed).
			ReloadOn(camera.PhotoTaken).
			Message("Saved").
			Dark().
			Accent("#f53003").
			Background("#111110").
			Children(
				v.Text("Title").Title().Center().Bold().Lines(2),
				v.Text("Headline").Headline().Tone(v.Accent),
				v.Text("Caption").Caption().Tone(v.Danger),
				v.Text("Success").Tone(v.Success),
				v.Text("Warning").Tone(v.Warning),
				v.Image("/photos/1.jpg").Height(180).Aspect(1.5).Contain().Corner(12).Alt("The lookout"),
				v.Image("https://example.com/me.png").Circle(),
				v.Icon("star").Size(24).Tone(v.Accent).Label("Favourite"),
				v.Row(v.Text("Left"), v.Text("Right")).Spacing(8).Top(),
				v.Column(v.Text("One"), v.Text("Two")).Spacing(4).Center().Padding(16),
				v.Card(v.Text("In a card")).On(v.Visit("/card")),
				v.Section(v.Item("Plain")).Footer("Footnote"),
				v.Section(
					v.Item("Everything").Subtitle("Sub").Detail("Detail").Icon("map").Chevron(false).Danger().On(v.Reload()),
					v.Item("With an image").Image(v.Image("/thumbs/1.jpg").Circle()).Chevron(true),
				).Title("Items"),
				v.Button("Save", v.Submit("/save").Method("put")).Icon("check").FullWidth(),
				v.Button("Tonal", v.Back()).Tonal(),
				v.Button("Outlined", v.Reload()).Outlined(),
				v.Button("Delete", v.Submit("/delete").Method("delete").ConfirmDestructive("Delete?", "It's gone for good.", "Delete").RefreshParent()).Plain().Danger(),
				v.Button("Replace", v.Visit("/elsewhere").Replace().Confirm("Leave?", "Leave")),
				v.Toggle("alerts", "Alerts", true).Subtitle("Tell me").On(v.Submit("/alerts")),
				v.Toggle("quiet", "Quiet", false),
				v.Spacer().Size(24),
				v.Spacer(),
				v.Divider(),
				v.Badge("New"),
				v.Badge("Old").Tone(v.Muted),
				v.Badge("Plain").Tone(v.Default),
				v.Countdown(1_767_225_600).Title().Bold().Center().Tone(v.Accent).Done("Time's up"),
				v.Stopwatch(1_767_222_000).Caption().Muted(),
				v.Empty("Nothing here").Icon("inbox").Message("Drop one").Button(v.Button("Drop", v.Submit("/drop"))),
				v.Empty("Bare"),
			)
	},
	"form": func() v.Screen {
		return v.NewScreen("New waypoint").
			Light().
			Message("").
			Child(v.Field("name").Label("Name").Value("The lookout").Placeholder("Where?").Error("It's taken")).
			Child(v.Field("email").Email()).
			Child(v.Field("count").Number()).
			Child(v.Field("password").Password()).
			Child(v.Field("code").Secret()).
			Child(v.Field("note").Multiline()).
			Child(v.Field("site").URL()).
			Child(v.Field("tel").Phone()).
			Child(v.RichText("story").
				Value([]any{
					map[string]any{"insert": "Day one", "attributes": map[string]any{"bold": true}},
					map[string]any{"insert": "\n", "attributes": map[string]any{"header": 2}},
				}).
				Placeholder("What happened?").
				Save(v.Submit("/waypoints/1/story").Method("put")).
				Error("Too long")).
			Child(v.RichText("blank")).
			Child(v.Button("Save", v.Submit("/waypoints")))
	},
	"navigation": func() v.Screen {
		return v.NewScreen("Quests").
			TabBar(
				v.TabItem("map", "Quests", "/").Selected(),
				v.TabItem("star", "Leaderboard", "/leaderboard").Badge("2"),
				v.TabItem("settings", "Settings", "/settings").Badge(""),
			).
			Action("add", "New quest", v.Visit("/quests/new").Sheet()).
			Child(v.Button("See the leaderboard", v.Visit("/leaderboard").Tab())).
			Child(v.Button("Edit", v.Visit("/quests/1/edit").Sheet().Confirm("Edit it?", "Edit"))).
			Child(v.Button("Settings", v.Visit("/settings").Sheet().Tab()))
	},
	"lists": func() v.Screen {
		return v.NewScreen("Photos").
			Search(v.Search("q").Placeholder("Find a photo").Value("falls")).
			Child(v.Keyed("recent", v.Section(v.Item("The falls"), v.Item("The lookout")).Title("Recent").More("/photos?page=2"))).
			Child(v.Section(v.Item("The last")).More("")).
			Child(v.Grid(
				v.Image("/photos/1.jpg").Alt("The falls").On(v.Visit("/photos/1")),
				v.Image("/photos/2.jpg").Aspect(1),
				v.Text("Three across"),
			).Columns(3).Spacing(4)).
			Child(v.Grid(v.Text("Two across"))).
			Child(v.Grid(v.Text("One")).Columns(0))
	},
	"asking": func() v.Screen {
		return v.NewScreen("Notes").
			Message("Deleted “Groceries”").
			MessageAction("Undo", v.Submit("/notes/1/restore")).
			Child(v.Text("Read the **terms** and [the guide](/guide), or `ask`.").Markdown().Muted()).
			Child(v.Item("Groceries").On(v.Submit("/notes/1/rename").Prompt(
				v.Prompt("Rename the note", "title").Message("Its new name").Placeholder("Title").Value("Groceries").Button("Rename")))).
			Child(v.Button("Add", v.Submit("/notes").Prompt(v.Prompt("New note", "title").Value(""))))
	},
	"media": func() v.Screen {
		return v.NewScreen("Places").
			Child(v.Map().Center(-36.8485, 174.7633).Zoom(13).Height(300).Pin(
				v.Pin(-36.85, 174.76).Title("The lookout").Subtitle("3 km").On(v.Visit("/places/1")),
				v.Pin(-36.86, 174.77),
			)).
			Child(v.Map().Pin(v.Pin(-36.85, 174.76).Title("Alone"))).
			Child(v.Video("https://laranative.com/intro.mp4").Aspect(1.5).Autoplay().Muted().Loops()).
			Child(v.Video("/data/recorded.mp4"))
	},
	"controls": func() v.Screen {
		return v.NewScreen("Controls").
			Child(v.Select("size", v.Choice("s", "Small"), v.Choice("m", "Medium").Subtitle("Most pick this").Icon("star")).
				Label("Size").Value("m").Placeholder("Choose one").Error("Pick one").On(v.Submit("/size"))).
			Child(v.Select("bare", v.Choice("a", "A"))).
			Child(v.Segmented("range", v.Choice("week", "Week"), v.Choice("month", "Month")).Value("month").On(v.Reload())).
			Child(v.Segmented("plain", v.Choice("a", "A"))).
			Child(v.Checkbox("terms", "I agree", true).Subtitle("To the terms").On(v.Submit("/terms"))).
			Child(v.Checkbox("news", "News", false)).
			Child(v.Radio("plan", v.Choice("free", "Free").Subtitle("For now"), v.Choice("pro", "Pro")).
				Value("pro").Error("Choose a plan").On(v.Submit("/plan"))).
			Child(v.Radio("blank", v.Choice("x", "X"))).
			Child(v.Slider("distance", 0, 50).Value(5).Step(1).Label("Distance").Unit("km").On(v.Submit("/distance"))).
			Child(v.Slider("volume", 0, 1)).
			Child(v.Stepper("guests", "Guests", 2).Range(1, 8).Step(1).On(v.Submit("/guests"))).
			Child(v.Stepper("count", "Count", 0)).
			Child(v.Date("on").Label("On").Value("2026-12-08").Min("2026-01-01").Max("2027-12-31").Error("Too late").On(v.Submit("/on"))).
			Child(v.Date("at").Time().Value("14:30")).
			Child(v.Date("when").DateTime()).
			Child(v.Chips("tags", v.Choice("red", "Red").Icon("star"), v.Choice("blue", "Blue")).Selected("red").On(v.Reload())).
			Child(v.Chips("one", v.Choice("a", "A")).Single()).
			Child(v.Progress(0.4).Label("Uploading").Tone(v.Accent)).
			Child(v.Progress(1.5).Circle()).
			Child(v.Spinner().Label("Loading")).
			Child(v.Disclosure("More", v.Text("Hidden")).Subtitle("Details").Open()).
			Child(v.Disclosure("Less", v.Text("Also hidden"))).
			Child(v.Tabs(
				v.Tab("list", "List", v.Text("A list")).Icon("list"),
				v.Tab("map", "Map", v.Text("A map")),
			).Name("view").Value("map").On(v.Submit("/view"))).
			Child(v.Tabs(v.Tab("only", "Only", v.Text("One")))).
			Child(v.Pager(v.Text("One"), v.Text("Two")).Name("page").Value(1).Height(180)).
			Child(v.Pager(v.Text("Only"))).
			Child(v.Menu("More",
				v.MenuItem("Rename", v.Visit("/rename")).Icon("edit"),
				v.MenuItem("Delete", v.Submit("/delete").Method("delete")).Danger(),
			).Icon("more")).
			Child(v.Menu("", v.MenuItem("Share", v.Open("https://laranative.com")))).
			Child(v.Section(
				v.Keyed("note-1", v.Item("A note").
					Menu(v.MenuItem("Pin", v.Submit("/notes/1/pin")).Icon("pin")).
					Swipe(
						v.MenuItem("Delete", v.Submit("/notes/1").Method("delete")).Icon("delete").Danger(),
						v.MenuItem("Done", v.Submit("/notes/1/done")).Icon("check"),
					)),
				v.Keyed("note-2", v.Item("Another")),
			)).
			Child(v.Keyed("score", v.Text("42").Title().Animated()))
	},
}

// decode turns JSON into plain values, numbers as float64, to compare.
func decode(raw []byte) any {
	var out any
	if err := json.Unmarshal(raw, &out); err != nil {
		return string(raw)
	}
	return out
}

// plain turns a Go value into the same plain values, through JSON.
func plain(value any) any {
	raw, err := json.Marshal(value)
	if err != nil {
		return err.Error()
	}
	return decode(raw)
}

func cases(t *testing.T, name string) []map[string]any {
	t.Helper()
	raw, err := os.ReadFile(filepath.Join("..", "conformance", name))
	if err != nil {
		t.Fatalf("the conformance file %s: %v", name, err)
	}
	var found []map[string]any
	if err := json.Unmarshal(raw, &found); err != nil {
		t.Fatalf("%s: %v", name, err)
	}
	return found
}

// covered fails for a case in the file without a Go version, or the other way round.
func covered[F any](t *testing.T, file string, fileCases []map[string]any, implemented map[string]F) {
	t.Helper()
	seen := map[string]bool{}
	for _, c := range fileCases {
		name := c["case"].(string)
		seen[name] = true
		if _, ok := implemented[name]; !ok {
			t.Errorf("%s: case %q has no Go version", file, name)
		}
	}
	for name := range implemented {
		if !seen[name] {
			t.Errorf("%s: Go has case %q, which the file doesn't", file, name)
		}
	}
}

func same(t *testing.T, file, name, what string, expected, found any) {
	t.Helper()
	if !reflect.DeepEqual(expected, found) {
		e, _ := json.Marshal(expected)
		f, _ := json.Marshal(found)
		t.Errorf("%s: case %q: %s differ\n  expected %s\n  found    %s", file, name, what, e, f)
	}
}

func TestCalls(t *testing.T) {
	file := cases(t, "calls.json")
	covered(t, "calls.json", file, calls)
	for _, c := range file {
		name := c["case"].(string)
		run, ok := calls[name]
		if !ok {
			continue
		}
		answers := map[string]json.RawMessage{}
		for function, answer := range c["answers"].(map[string]any) {
			answers[function], _ = json.Marshal(answer)
		}
		phone.mu.Lock()
		phone.answers, phone.calls = answers, nil
		phone.mu.Unlock()
		laranative.PhoneChanged()

		returns := plain(run(context.Background()))
		phone.mu.Lock()
		made := plain(phone.calls)
		phone.mu.Unlock()
		if made == nil {
			made = []any{}
		}
		same(t, "calls.json", name, "the calls", c["calls"], made)
		same(t, "calls.json", name, "the results", c["returns"], returns)
	}
}

func TestEvents(t *testing.T) {
	file := cases(t, "events.json")
	covered(t, "events.json", file, events)
	for _, c := range file {
		name := c["case"].(string)
		helper, ok := events[name]
		if !ok {
			continue
		}
		event := c["event"].(map[string]any)
		payload, _ := json.Marshal(event["payload"])
		found := plain(helper(laranative.NativeEvent{Name: event["name"].(string), Payload: payload}))
		same(t, "events.json", name, "the results", c["returns"], found)
	}
}

func TestFunctions(t *testing.T) {
	file := cases(t, "functions.json")
	covered(t, "functions.json", file, functions)
	for _, c := range file {
		name := c["case"].(string)
		function, ok := functions[name]
		if !ok {
			continue
		}
		found := plain(function(c["input"].(map[string]any)))
		expected := c["returns"]
		if e, isNumber := expected.(float64); isNumber {
			f, _ := found.(float64)
			if diff := e - f; diff > 1e-9*max(1, e) || diff < -1e-9*max(1, e) {
				t.Errorf("functions.json: case %q: %v, not %v", name, f, e)
			}
			continue
		}
		same(t, "functions.json", name, "the results", expected, found)
	}
}

func TestScreens(t *testing.T) {
	file := cases(t, "screens.json")
	covered(t, "screens.json", file, screens)
	for _, c := range file {
		name := c["case"].(string)
		build, ok := screens[name]
		if !ok {
			continue
		}
		same(t, "screens.json", name, "the screen", c["screen"], plain(build()))
	}
}

// Each screen, written as markup in conformance/markup, is the screen its builders make.
func TestMarkupMakesTheScreensTheBuildersDo(t *testing.T) {
	for _, c := range cases(t, "screens.json") {
		name := c["case"].(string)
		path := filepath.Join("..", "conformance", "markup", name+".html")
		markup, err := os.ReadFile(path)
		if err != nil {
			t.Errorf("%s: %v", path, err)
			continue
		}
		screen, err := v.FromMarkup(string(markup))
		if err != nil {
			t.Errorf("%s: %v", path, err)
			continue
		}
		same(t, "screens.json", name, "the screen "+path+" makes", c["screen"], plain(screen))
	}
}
