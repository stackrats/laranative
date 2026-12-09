package feature_test

import (
	"testing"

	"go.laravel.com/laraveltest"

	"laranative.com/go/view"

	"app/tests"
)

func places(query string) view.Screen {
	return view.NewScreen("Places").Refreshable().Search(view.Search("q").Placeholder("Find a place").Value(query))
}

func place(name, distance string) view.ItemNode {
	return view.Item(name).Icon("place").Subtitle(distance)
}

func TestThePlacesScreenIsATemplate(t *testing.T) {
	for name, debug := range map[string]string{
		"on the server": "true",
		// The phone build runs with APP_DEBUG off, so its views are those it embeds.
		"from the views the phone build embeds": "false",
	} {
		t.Run(name, func(t *testing.T) {
			client := tests.New(t, laraveltest.Env(map[string]string{"APP_DEBUG": debug}))

			client.Get("/places").AssertOK().
				AssertHeader("Content-Type", view.ContentType).
				AssertExactJSON(places("").Child(view.Section(
					view.Keyed("place-1", place("The waterfall", "1.2 km north").Detail("Visited")),
					view.Keyed("place-2", place("The lookout", "3 km east")),
					view.Keyed("place-3", place("The old mill", "4.5 km west")),
				).Title("Nearby")).JSON())

			client.Get("/places?q=LOOK").AssertOK().
				AssertExactJSON(places("LOOK").Child(view.Section(
					view.Keyed("place-2", place("The lookout", "3 km east")),
				).Title("Nearby")).JSON())

			client.Get("/places?q=Tom's+%22volcano%22").AssertOK().
				AssertExactJSON(places(`Tom's "volcano"`).Child(
					view.Empty("No places").Icon("search").Message(`Nothing nearby is called “Tom's "volcano"”.`),
				).JSON())
		})
	}
}
