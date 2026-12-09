package routes

import (
	"net/http"

	"go.laravel.com/config"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"app/handlers/account"
	"app/handlers/tasks"
)

func Web(route *routing.Router, cfg *config.Config) {
	// The phone's screens: its tabs, Tasks and Account (resources/views/layouts/app.html)...
	route.Get("/", tasks.Index)
	route.Post("/tasks", tasks.Store)
	route.Post("/tasks/{uuid}/done", tasks.Done)
	route.Delete("/tasks/{uuid}", tasks.Destroy)

	route.Get("/account", account.Show)
	route.Post("/account", account.Store)
	route.Delete("/account", account.Destroy)

	route.Fallback(func(*web.Request) *web.Response {
		return web.Abort(http.StatusNotFound)
	})
}
