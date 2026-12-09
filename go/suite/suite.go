// Package suite serves LaraNative's runtime suite's routes (conformance/runtime.md) from a Laravel
// Go app, for the suite to run against: pages, requests whole, sessions, native calls, events,
// streams and the queue, through the phone app's shell.
//
// laranative.com/go/phone adds it to an app built with -tags laranative_suite, and an app never
// serves it otherwise.
package suite

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"os"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/config"
	"go.laravel.com/queue"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	laranative "laranative.com/go"
)

// Package is the suite's routes, its listener and its job.
type Package struct{}

// Register adds them to the app.
func (Package) Register(app *laravel.Registrar) error {
	app.Web(routes)
	// The echo reads the request as it came, with no CSRF check...
	app.Bare(func(route *routing.Router, _ *config.Config) {
		route.Post("/_suite/echo", echo)
	})
	app.Listeners(laravel.Listen(listen))
	app.Jobs(Mark{})
	return nil
}

func routes(route *routing.Router, cfg *config.Config) {
	route.Get("/_suite/hello", func(*web.Request) *web.Response { return web.Text("hello") })
	route.Get("/_suite/large", func(r *web.Request) *web.Response {
		bytes, _ := strconv.Atoi(r.URL.Query().Get("bytes"))
		return web.Text(strings.Repeat("x", bytes))
	})
	route.Get("/_suite/redirect", func(*web.Request) *web.Response { return web.Redirect("/_suite/hello") })
	route.Get("/_suite/env", func(*web.Request) *web.Response { return web.Text(cfg.App.Name) })

	route.Get("/_suite/session/put", func(r *web.Request) *web.Response {
		r.Session().Put("suite", r.URL.Query().Get("value"))
		return web.Text("kept")
	})
	route.Get("/_suite/session/get", func(r *web.Request) *web.Response {
		value, _ := r.Session().Get("suite").(string)
		return web.Text(value)
	})

	route.Get("/_suite/call/{function}", call)

	route.Get("/_suite/events", func(*web.Request) *web.Response {
		pinged.Lock()
		defer pinged.Unlock()
		if pinged.payload == nil {
			return web.JSON(nil)
		}
		return web.JSON(pinged.payload)
	})

	route.Get("/_suite/stream", func(*web.Request) *web.Response {
		return web.StreamEvents(func(send func(web.Event) error) error {
			for i := 1; i <= 3; i++ {
				if i > 1 {
					time.Sleep(50 * time.Millisecond)
				}
				if err := send(web.Event{Name: "message", Data: i}); err != nil {
					return err
				}
			}
			return nil
		})
	})
	route.Get("/_suite/stream/endless", func(*web.Request) *web.Response {
		return web.StreamEvents(func(send func(web.Event) error) error {
			defer ended.Add(1)
			for i := 1; ; i++ {
				if err := send(web.Event{Name: "message", Data: i}); err != nil {
					return err
				}
				time.Sleep(20 * time.Millisecond)
			}
		})
	})
	route.Get("/_suite/stream/ended", func(*web.Request) *web.Response {
		return web.Text(strconv.FormatInt(ended.Load(), 10))
	})

	route.Get("/_suite/queue", func(r *web.Request) *web.Response {
		if _, err := queue.Dispatch(r.Context(), Mark{Path: r.URL.Query().Get("path")}); err != nil {
			return web.Text(err.Error())
		}
		return web.Text("queued")
	})
}

// echo answers with the request as the app received it.
func echo(r *web.Request) *web.Response {
	body, err := io.ReadAll(r.Body)
	if err != nil {
		return web.Text(err.Error()).WithStatus(http.StatusBadRequest)
	}
	start := string(body)
	if len(start) > 16 {
		start = start[:16]
	}
	return web.JSON(map[string]any{
		"method": r.Method,
		"path":   r.URL.Path,
		"query":  r.URL.RawQuery,
		"header": r.Header.Get("x-suite"),
		"length": len(body),
		"start":  start,
	})
}

// call calls the native function the path names, and answers with how it went.
func call(r *web.Request) *web.Response {
	result, err := laranative.Call(r.Context(), r.PathValue("function"), map[string]string{"from": "the suite"})
	var native *laranative.Error
	switch {
	case err == nil:
		return web.JSON(map[string]any{"result": result})
	case errors.Is(err, laranative.ErrUnavailable):
		return web.JSON(map[string]any{"error": "unavailable"})
	case errors.As(err, &native):
		return web.JSON(map[string]any{"error": "native", "code": native.Code, "message": native.Message})
	default:
		return web.JSON(map[string]any{"error": err.Error()})
	}
}

// The last ping's payload, and how many endless streams have ended.
var (
	pinged struct {
		sync.Mutex
		payload json.RawMessage
	}
	ended atomic.Int64
)

func listen(_ context.Context, event laranative.NativeEvent) error {
	switch event.Name {
	case `LaraNative\Suite\Ping`:
		pinged.Lock()
		pinged.payload = event.Payload
		pinged.Unlock()
	case `LaraNative\Suite\Fail`:
		return errors.New("the listener failed")
	}
	return nil
}

// Mark writes "ran" to the file at Path: the suite queues it, to see the queue run in the app's
// time in the background.
type Mark struct {
	Path string
}

// Handle writes the file.
func (m Mark) Handle(context.Context) error {
	return os.WriteFile(m.Path, []byte("ran"), 0o600)
}
