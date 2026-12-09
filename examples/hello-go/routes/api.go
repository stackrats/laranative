package routes

import (
	laravel "go.laravel.com"
	"go.laravel.com/config"
	"go.laravel.com/middleware"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"app/handlers/account"
)

func API(route *routing.Router, cfg *config.Config) {
	route.Get("/version", version)

	// Phones signing in, for a token each (ten tries a minute, against guessing), and what they sync
	// behind it...
	route.Post("/laranative/tokens", account.SignIn).Middleware(middleware.ThrottlePerMinute(10))
	route.Delete("/laranative/tokens", account.SignOut)
	route.Middleware(account.DeviceTokens).Group(func(route *routing.Router) {
		route.Post("/sync/tasks", account.SyncTasks)
		route.Post("/laranative/push-tokens", account.PushToken)
	})
}

func version(*web.Request) *web.Response {
	return web.JSON(map[string]string{"laravel": laravel.Version})
}
