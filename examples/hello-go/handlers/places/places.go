// Package places is a native screen written as a template, resources/views/places/index.html,
// rather than with the builders.
package places

import (
	"strings"

	"go.laravel.com/web"

	"laranative.com/go/view"
)

// Place is somewhere to walk to.
type Place struct {
	ID       int
	Name     string
	Distance string
	Visited  bool
}

var nearby = []Place{
	{ID: 1, Name: "The waterfall", Distance: "1.2 km north", Visited: true},
	{ID: 2, Name: "The lookout", Distance: "3 km east"},
	{ID: 3, Name: "The old mill", Distance: "4.5 km west"},
}

type search struct {
	Query string `json:"q"`
}

// Index is the places nearby, or those whose names have what's searched for.
func Index(r *web.Request) *web.Response {
	searched, err := r.Query[search]()
	if err != nil {
		return web.Fail(err)
	}
	var found []Place
	for _, place := range nearby {
		if strings.Contains(strings.ToLower(place.Name), strings.ToLower(searched.Query)) {
			found = append(found, place)
		}
	}
	return view.Template(r, "places.index", map[string]any{"Query": searched.Query, "Places": found})
}
