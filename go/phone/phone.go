// Package phone runs a Laravel Go application inside a LaraNative phone app, as a library the
// app's shell loads: there's no server and no open port. The shell sends it the webview's
// requests and the phone's events, and it sends the shell its native calls.
//
// The phone build has a main package of its own, which names the application's options. Build
// it with -buildmode=c-shared for Android, or c-archive for iOS:
//
//	package main
//
//	import (
//		"laranative.com/go/phone"
//
//		"app/bootstrap"
//	)
//
//	func init() { phone.Use(bootstrap.Options) }
//
//	func main() {}
package phone

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"math/rand/v2"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/config"
	"go.laravel.com/console"
	"go.laravel.com/crypt"
	"go.laravel.com/event"
	"go.laravel.com/queue"

	laranative "laranative.com/go"
)

var (
	options   func() laravel.Options
	app       *laravel.App
	running   = make(chan struct{})
	startOnce sync.Once
	startErr  error
	// suitePackages is what a build for LaraNative's runtime suite adds to the application.
	suitePackages []laravel.Package
)

// Use makes the application options returns the one the phone app runs. Call it from the phone
// build's main package, in init.
func Use(o func() laravel.Options) {
	options = o
}

// setup is what the shell starts the application with.
type setup struct {
	// BasePath is the application's directory on the phone, with its public, resources and
	// storage.
	BasePath string `json:"base_path"`
	// Origin is the URL its pages load from, such as http://laravel.localhost.
	Origin string `json:"origin"`
	// Env is what the app sets over the defaults below.
	Env [][2]string `json:"env"`
	// Mode is "phone", inside the app on its own, or "dev", on the computer for LaraNative Dev,
	// with the project's own .env and database.
	Mode string `json:"mode"`
}

func start(raw string) error {
	startOnce.Do(func() {
		defer close(running)
		defer func() {
			if r := recover(); r != nil {
				slog.Error("panic while starting the application", "panic", r)
				startErr = fmt.Errorf("panic while starting the application: %v", r)
			}
		}()
		startErr = boot(raw)
	})
	return startErr
}

func boot(raw string) error {
	if options == nil {
		return errors.New("the phone build's main package didn't call phone.Use(bootstrap.Options)")
	}
	var s setup
	if err := json.Unmarshal([]byte(raw), &s); err != nil {
		return fmt.Errorf("the shell's setup isn't JSON: %w", err)
	}
	o := options()
	// LaraNative's runtime suite, in a build for it (-tags laranative_suite)...
	o.Packages = append(o.Packages, suitePackages...)
	if s.Mode == "dev" {
		// The project's own .env, which libraries read from the process, as laravel.Run has it...
		env := config.ReadEnv(s.BasePath)
		if err := env.Export(); err != nil {
			return fmt.Errorf("couldn't set .env's variables: %w", err)
		}
		// ...at the address phones load it from, with the frontend that's built here, as the phone
		// app carries its own, and not a CDN's...
		overrides := map[string]string{"APP_URL": s.Origin, "ASSET_URL": ""}
		// ...and a project with no database or key of its own gets the phone's: SQLite in
		// storage/app, and a key kept in storage.
		if _, ok := env.Lookup("DATABASE_URL"); !ok {
			overrides["DATABASE_URL"] = "sqlite://" + filepath.Join(s.BasePath, "storage/app/database.sqlite")
			o.Drivers = withSQLite(o.Drivers)
		}
		if _, ok := env.Lookup("APP_KEY"); !ok {
			key, err := appKey(s.BasePath)
			if err != nil {
				return err
			}
			overrides["APP_KEY"] = key
		}
		for _, pair := range s.Env {
			overrides[pair[0]] = pair[1]
		}
		o.Env = env.With(overrides)
	} else {
		key, err := appKey(s.BasePath)
		if err != nil {
			return err
		}
		o.Env = config.NewEnv(environment(s, key))
		// The phone's database is SQLite...
		o.Drivers = withSQLite(o.Drivers)
	}

	started, err := laravel.New(o)
	if err != nil {
		return fmt.Errorf("the application couldn't be built: %w", err)
	}
	var output bytes.Buffer
	if err := started.Call(context.Background(), console.New(nil, &output, &output), "migrate", "--force"); err != nil {
		return fmt.Errorf("migrating the database failed: %w\n%s", err, output.String())
	}

	app = started
	if o.Env.String("QUEUE_CONNECTION", "") == "database" {
		go work()
	}
	go tick(app)
	go scheduleEachMinute()
	return nil
}

// environment is what a phone needs: SQLite in the application's own directory, and no outside
// services, as Laravel Rust's runs with.
func environment(s setup, key string) map[string]string {
	vars := map[string]string{
		"APP_ENV":        "production",
		"APP_DEBUG":      "false",
		"APP_KEY":        key,
		"APP_URL":        s.Origin,
		"APP_BASE_PATH":  s.BasePath,
		"DATABASE_URL":   "sqlite://" + filepath.Join(s.BasePath, "storage/app/database.sqlite"),
		"SESSION_DRIVER": "database",
		// An app keeps you signed in, as phones' apps do, rather than for a browser's two hours...
		"SESSION_LIFETIME": "43200",
		"CACHE_STORE":      "database",
		// Jobs wait in the app's own database and run beside its requests...
		"QUEUE_CONNECTION":     "database",
		"BROADCAST_CONNECTION": "log",
		"MAIL_MAILER":          "log",
		"SMS_SENDER":           "log",
		"INERTIA_SSR":          "false",
		"OTEL_SDK_DISABLED":    "true",
	}
	for _, pair := range s.Env {
		vars[pair[0]] = pair[1]
	}
	return vars
}

// appKey is the installation's encryption key, made on first launch and kept in its storage.
func appKey(basePath string) (string, error) {
	path := filepath.Join(basePath, "storage/app.key")
	if saved, err := os.ReadFile(path); err == nil && strings.TrimSpace(string(saved)) != "" {
		return strings.TrimSpace(string(saved)), nil
	}
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		return "", fmt.Errorf("couldn't create %s for the application's key: %w", filepath.Dir(path), err)
	}
	key := crypt.GenerateKey(crypt.AES256CBC)
	if err := os.WriteFile(path, []byte(key), 0o600); err != nil {
		return "", fmt.Errorf("couldn't keep the application's key in %s: %w", path, err)
	}
	return key, nil
}

// work runs the application's queued jobs beside its requests, as a worker would on a server: a
// phone has no other process to run one in. It works the queue until it's empty, then looks again
// after queueIdle, as Laravel Rust's runtime does.
func work() {
	defer func() {
		if r := recover(); r != nil {
			slog.Error("panic in queue worker", "panic", r)
		}
	}()
	for {
		err := func() (err error) {
			defer func() {
				if r := recover(); r != nil {
					slog.Error("panic while working queue", "panic", r)
					err = fmt.Errorf("panic: %v", r)
				}
			}()
			return app.Call(context.Background(), console.New(nil, io.Discard, io.Discard), "queue:work", "--stop-when-empty")
		}()
		if err != nil {
			slog.Error("the queue worker failed; trying again in half a minute", "error", err)
			time.Sleep(30 * time.Second)
			continue
		}
		time.Sleep(queueIdle)
	}
}

// queueIdle is how long the worker waits after the queue empties before looking again.
const queueIdle = 2 * time.Second

// backgroundWait is how long the app's time in the background waits for jobs the worker beside it
// is running.
const backgroundWait = time.Minute

// workQueue runs the jobs waiting, returning once none is waiting or running, and the
// application's background work is done, or after
// backgroundWait: the phone's time in the background may end soon after. The worker beside the app
// may have just taken a job, and a worker started now would find the queue empty and stop while
// that job still runs, so the queue's sizes say when it's done.
func workQueue() {
	<-running
	if app == nil {
		return
	}
	deadline := time.Now().Add(backgroundWait)
	for {
		if err := app.Call(context.Background(), console.New(nil, io.Discard, io.Discard), "queue:work", "--stop-when-empty"); err != nil {
			slog.Error("the queue worker failed", "error", err)
			return
		}
		left, ok := jobsLeft()
		if !ok || left == 0 {
			break
		}
		if time.Now().After(deadline) {
			slog.Warn("the app's time in the background is ending with jobs not done", "left", left)
			return
		}
		time.Sleep(100 * time.Millisecond)
	}
	// ...and so has what listeners and jobs left to run beside them (laravel.Background).
	ctx, cancel := context.WithDeadline(context.Background(), deadline)
	defer cancel()
	if err := app.WaitBackground(ctx); err != nil {
		slog.Warn("the app's time in the background is ending with work not done", "error", err)
	}
}

// jobsLeft is the jobs waiting or running on the default queue connection, when it can count them.
func jobsLeft() (int64, bool) {
	ctx := app.Context(context.Background())
	queues := queue.From(ctx)
	if queues == nil {
		return 0, false
	}
	sizes, counted, err := queues.Sizes(ctx, queues.DefaultConnection(), "")
	if err != nil || !counted {
		return 0, false
	}
	return sizes.Pending + sizes.Reserved, true
}

// background runs work as Laravel runs app's own background work, and closes the channel it returns
// once work has returned or panicked: Laravel reports either. The context has somewhere for
// laravel.OnFinish to leave what runs at the end, which app.Context's alone doesn't.
func background(app *laravel.App, work func(ctx context.Context) error) <-chan struct{} {
	done := make(chan struct{})
	laravel.Background(app.Context(context.Background()), func(ctx context.Context) error {
		defer close(done)
		return work(ctx)
	})
	return done
}

// untilNext is how long t waits for its next run: Every, give or take its Jitter.
func untilNext(t laravel.Tick) time.Duration {
	if t.Jitter <= 0 {
		return t.Every
	}
	return t.Every - t.Jitter + rand.N(2*t.Jitter+1)
}

// tick runs app's ticks meant for its server, as serve would: the phone app serves
// the application's requests.
func tick(app *laravel.App) {
	defer func() {
		if r := recover(); r != nil {
			slog.Error("panic in tick scheduler", "panic", r)
		}
	}()
	host := laravel.Host{Kind: laravel.HostServer}
	for _, t := range app.Ticks() {
		go func() {
			defer func() {
				if r := recover(); r != nil {
					slog.Error("panic in tick", "tick", t.Name, "panic", r)
				}
			}()
			wait := untilNext(t)
			if t.Immediately {
				wait = 0
			}
			for {
				time.Sleep(wait)
				<-background(app, func(ctx context.Context) error {
					if t.When != nil && !t.When(host) {
						return nil
					}
					if err := t.Run(ctx); err != nil {
						return fmt.Errorf("the tick %s failed: %w", t.Name, err)
					}
					return nil
				})
				wait = untilNext(t)
			}
		}()
	}
}

// scheduleEachMinute runs the tasks due, as `schedule:run` from cron would: as the app starts, then
// at the start of each minute while it runs.
func scheduleEachMinute() {
	defer func() {
		if r := recover(); r != nil {
			slog.Error("panic in minute scheduler", "panic", r)
		}
	}()
	for {
		func() {
			defer func() {
				if r := recover(); r != nil {
					slog.Error("a scheduled task panicked", "panic", r)
				}
			}()
			if err := app.Call(context.Background(), console.New(nil, io.Discard, io.Discard), "schedule:run"); err != nil {
				slog.Error("a scheduled task failed", "error", err)
			}
		}()
		now := time.Now()
		time.Sleep(now.Truncate(time.Minute).Add(time.Minute).Sub(now))
	}
}

// handle answers one HTTP/1.1 request with an HTTP/1.1 response, through the application's
// handler, in memory.
func handle(raw []byte) (out []byte) {
	defer func() {
		if r := recover(); r != nil {
			slog.Error("panic in handle", "panic", r)
			out = respond(http.StatusInternalServerError, fmt.Sprintf("panic: %v", r))
		}
	}()
	request, err := http.ReadRequest(bufio.NewReader(bytes.NewReader(raw)))
	if err != nil {
		return respond(http.StatusBadRequest, "The request couldn't be read: "+err.Error())
	}
	select {
	case <-running:
	default:
		return respond(http.StatusServiceUnavailable, "The application is still starting.")
	}
	if app == nil {
		msg := "The application failed to start."
		if startErr != nil {
			msg = "The application failed to start: " + startErr.Error()
		}
		return respond(http.StatusInternalServerError, msg)
	}
	request.RemoteAddr = "127.0.0.1:0"

	recorder := httptest.NewRecorder()
	app.ServeHTTP(recorder, request)
	response := recorder.Result()
	body := recorder.Body.Bytes()
	response.ContentLength = int64(len(body))
	response.TransferEncoding = nil
	response.Header.Del("Transfer-Encoding")
	response.Body = io.NopCloser(bytes.NewReader(body))

	var buf bytes.Buffer
	if err := response.Write(&buf); err != nil {
		return respond(http.StatusInternalServerError, "The response couldn't be written: "+err.Error())
	}
	return buf.Bytes()
}

func respond(status int, message string) []byte {
	response := &http.Response{
		StatusCode:    status,
		ProtoMajor:    1,
		ProtoMinor:    1,
		Header:        http.Header{"Content-Type": {"text/plain; charset=utf-8"}},
		ContentLength: int64(len(message)),
		Body:          io.NopCloser(strings.NewReader(message)),
	}
	var out bytes.Buffer
	_ = response.Write(&out)
	return out.Bytes()
}

// dispatch runs the application's listeners for a native event.
func dispatch(name string, payload json.RawMessage) error {
	<-running
	if app == nil {
		if startErr != nil {
			return startErr
		}
		return errors.New("the application failed to start")
	}
	// (What a listener returns is the shell's to say, and a panic Laravel's.)
	err := fmt.Errorf("a listener for %s panicked: the log says where", name)
	<-background(app, func(ctx context.Context) error {
		err = event.Dispatch(ctx, laranative.NativeEvent{Name: name, Payload: payload})
		return nil
	})
	return err
}

// The native calls waiting for the shell's answers, by id.
var (
	waiting sync.Map
	calls   atomic.Uint64
)

type outcome struct {
	result json.RawMessage
	err    error
}

// shell is the bridge to the shell's function for native calls.
type shell struct {
	bridge bridge
}

func connect(b bridge) {
	if !laranative.Install(shell{bridge: b}) {
		slog.Warn("a native bridge was already installed; calls go to that one")
	}
	laranative.PhoneChanged()
}

func (s shell) Call(ctx context.Context, function string, parameters json.RawMessage) (json.RawMessage, error) {
	id := calls.Add(1)
	answered := make(chan outcome, 1)
	waiting.Store(id, answered)
	defer waiting.Delete(id)

	if !s.bridge.invoke(id, function, parameters) {
		return nil, laranative.ErrUnavailable
	}
	select {
	case result := <-answered:
		return result.result, result.err
	case <-ctx.Done():
		return nil, ctx.Err()
	}
}

func answer(id uint64, result json.RawMessage, kind int) {
	pending, ok := waiting.LoadAndDelete(id)
	if !ok {
		return
	}
	answered := pending.(chan outcome)
	var out outcome
	switch kind {
	case 0:
		out = outcome{result: result}
	case 2:
		out = outcome{err: laranative.ErrUnavailable}
	default:
		var failure struct {
			Function string `json:"function"`
			Code     string `json:"code"`
			Message  string `json:"message"`
		}
		if err := json.Unmarshal(result, &failure); err != nil && len(bytes.TrimSpace(result)) > 0 {
			failure.Message = string(result)
		}
		out = outcome{err: &laranative.Error{Function: failure.Function, Code: failure.Code, Message: failure.Message}}
	}
	select {
	case answered <- out:
	default:
	}
}
