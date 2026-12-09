package services

import (
	"context"
	"runtime"
	"strings"

	laravel "go.laravel.com"
	"go.laravel.com/config"
)

type Services struct {
	// Native is the phone app's settings.
	Native Native
}

// Native is the phone app's settings: .env's NATIVE_* keys, which LaraNative builds into the
// phone app, as the phone has no .env of its own.
type Native struct {
	// ServerURL is the app's server, which phones sign in to and sync their tasks with: where the
	// app is deployed, such as https://example.com (NATIVE_SERVER_URL).
	ServerURL string
}

func New(env *config.Env, app *laravel.App) Services {
	return Services{
		Native: Native{ServerURL: env.String("NATIVE_SERVER_URL", "")},
	}
}

func From(ctx context.Context) *Services {
	return laravel.ServicesOf[*Services](ctx)
}

// Server is the app's server, as this phone reaches it: none, when NATIVE_SERVER_URL isn't set.
func (n Native) Server() string {
	url := strings.TrimRight(strings.TrimSpace(n.ServerURL), "/")
	if runtime.GOOS == "android" {
		return FromTheEmulator(url)
	}
	return url
}

// FromTheEmulator is url as the Android emulator reaches it: on Android, localhost is the phone
// itself, and the emulator reaches the computer it runs on at 10.0.2.2. (A phone reaches it at its
// address on the network, which NATIVE_SERVER_URL says.)
func FromTheEmulator(url string) string {
	for _, host := range []string{"http://localhost", "http://127.0.0.1"} {
		if rest, ok := strings.CutPrefix(url, host); ok && (rest == "" || strings.HasPrefix(rest, ":") || strings.HasPrefix(rest, "/")) {
			return "http://10.0.2.2" + rest
		}
	}
	return url
}
