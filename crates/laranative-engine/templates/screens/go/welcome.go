// Package welcome is the app's first screen: native, drawn by Jetpack Compose on Android and
// SwiftUI on iOS. A route answers with a screen as it would with a page, and a tap on one is a
// request to the app's routes:
// https://laranative.com/docs/native-screens
package welcome

import (
	"fmt"

	laravel "go.laravel.com"
	"go.laravel.com/web"
	"laranative.com/go/view"
)

func Show(r *web.Request) *web.Response {
	return view.NewScreen("Welcome").
		Child(view.Text("Your Laravel app, on your phone").Headline()).
		Child(view.Text(fmt.Sprintf(
			"Laravel Go %s, running inside the app with its own SQLite database. This screen is "+
				"handlers/welcome/welcome.go: change it and save.",
			laravel.Version,
		)).Muted()).
		Child(view.Section(
			view.Item("Native screens").
				Subtitle("Routes answer with screens that Compose and SwiftUI draw").
				Icon("phone"),
			view.Item("The phone's features").
				Subtitle("laranative plugin add camera").
				Icon("camera"),
		).Title("What's here")).
		Child(view.Button(
			"LaraNative's guide",
			view.Open("https://laranative.com/docs"),
		).FullWidth()).
		Response()
}
