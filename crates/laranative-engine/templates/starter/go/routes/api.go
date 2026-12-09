package routes

import (
	laravel "go.laravel.com"
	"go.laravel.com/config"
	"go.laravel.com/middleware"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"app/handlers/api"
)

func API(route *routing.Router, cfg *config.Config) {
	route.Get("/version", version)

	// Phones signing in, for a token each (ten tries a minute, against guessing)...
	route.Post("/laranative/tokens", api.SignIn).Middleware(middleware.ThrottlePerMinute(10))
	route.Delete("/laranative/tokens", api.SignOut)
	// ...and what they do with it.
	route.Middleware(api.DeviceTokens).Group(func(route *routing.Router) {
		route.Post("/sync/tasks", api.SyncTasks)
		route.Post("/laranative/push-tokens", api.PushToken)
	})
}

func version(*web.Request) *web.Response {
	return web.JSON(map[string]string{"laravel": laravel.Version})
}
