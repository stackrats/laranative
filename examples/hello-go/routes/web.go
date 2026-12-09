package routes

import (
	"net/http"

	"go.laravel.com/config"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	laranative "laranative.com/go"

	"app/handlers/places"
	"app/handlers/welcome"
)

func Web(route *routing.Router, cfg *config.Config) {
	route.Get("/", welcome.Show)

	// A native screen, written as a template in resources/views.
	route.Get("/places", places.Index)

	// LaraNative's spike: a native call from a Laravel Go handler.
	route.Get("/native/toast", func(r *web.Request) *web.Response {
		if err := laranative.Toast(r.Context(), "Hello from Laravel Go"); err != nil {
			return web.Text(err.Error())
		}
		return web.Text("toasted")
	})

	route.Fallback(func(*web.Request) *web.Response {
		return web.Abort(http.StatusNotFound)
	})
}
