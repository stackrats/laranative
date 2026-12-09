package view

import (
	"fmt"

	laravelview "go.laravel.com/view"
	"go.laravel.com/web"
)

// Template answers with the screen the view name describes, rendered with data: a template in
// resources/views, as a page's is, that renders to a <screen>. It's Laravel Rust's
// laranative::view::screen, and the markup is [FromMarkup]'s.
//
//	func Index(r *web.Request) *web.Response {
//		return view.Template(r, "quests.index", map[string]any{"Quests": quests})
//	}
//
// resources/views/quests/index.html:
//
//	<screen title="Quests" refreshable>
//	    <section title="Yours">
//	        {{range .Quests}}
//	        <item visit="/quests/{{.ID}}">{{.Name}}</item>
//	        {{end}}
//	    </section>
//	</screen>
//
// It renders as web.View does, with Laravel's view helpers, so {{template}} and {{block}}
// layouts, old, error and session work as they do for a page; the response is the screen's, as
// [Screen.Response] gives. A view that can't be found or rendered, or that renders something that
// isn't a screen's markup, fails with a 500, naming the line that isn't.
//
// The template escapes values as html/template does for a page, which the screen reads back. An
// attribute it takes for a URL, such as src or url, keeps a value only if it's a web address or a
// path; give it a file on the phone, or a data URL, as a template.URL.
func Template(r *web.Request, name string, data any) *web.Response {
	markup, err := laravelview.Render(r, name, data)
	if err != nil {
		return web.Fail(err)
	}
	screen, err := FromMarkup(string(markup))
	if err != nil {
		return web.Fail(fmt.Errorf("the screen in the view `%s`, at %w", name, err))
	}
	return screen.Response()
}
