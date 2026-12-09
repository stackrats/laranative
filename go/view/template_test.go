package view_test

import (
	"html"
	"net/url"
	"strings"
	"testing"
	"testing/fstest"

	laravel "go.laravel.com"
	"go.laravel.com/config"
	"go.laravel.com/laraveltest"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"laranative.com/go/view"
)

type quest struct {
	ID   int
	Name string
	Done bool
}

// views are an application's resources/views: a layout, and the screens that fill it.
var views = fstest.MapFS{
	"layouts/screen.html": {Data: []byte(`<screen title="{{.Title}}" refreshable>{{block "body" .}}{{end}}</screen>`)},
	"quests/index.html": {Data: []byte(`{{template "layouts.screen" .}}
{{define "body"}}
    <section title="Yours">
        {{range .Quests}}
        <item key="quest-{{.ID}}" detail="{{if .Done}}Done{{end}}" visit="/quests/{{.ID}}">{{.Name}}</item>
        {{end}}
    </section>
{{end}}`)},
	"quests/create.html": {Data: []byte(`<screen title="New quest">
    <field name="name" label="Name" value="{{old "name"}}" error="{{error "name"}}"/>
    <button submit="/quests">Start</button>
</screen>`)},
	"broken.html": {Data: []byte("<screen>\n<item subtitel=\"x\">A</item>\n</screen>")},
}

func application() laravel.Options {
	return laravel.Options{
		Views: views,
		Routes: laravel.Routes{Web: func(route *routing.Router, _ *config.Config) {
			route.Get("/quests", func(r *web.Request) *web.Response {
				return view.Template(r, "quests.index", map[string]any{
					"Title":  "Quests",
					"Quests": []quest{{1, "The waterfall", true}, {2, "Tom's \"lookout\" & <mill>", false}},
				})
			})
			route.Get("/quests/create", func(r *web.Request) *web.Response {
				return view.Template(r, "quests.create", nil)
			})
			route.Post("/quests", func(r *web.Request) *web.Response {
				return web.Back().WithError("name", "That one's taken").WithInput()
			})
			route.Get("/broken", func(r *web.Request) *web.Response { return view.Template(r, "broken", nil) })
			route.Get("/missing", func(r *web.Request) *web.Response { return view.Template(r, "missing", nil) })
		}},
	}
}

func TestATemplateAnswersWithItsScreen(t *testing.T) {
	client := laraveltest.New(t, application(), laraveltest.Env(map[string]string{"SESSION_DRIVER": "memory"}))

	client.Get("/quests").AssertOK().
		AssertHeader("Content-Type", view.ContentType).
		AssertHeader("Cache-Control", "no-store").
		AssertExactJSON(view.NewScreen("Quests").Refreshable().Child(view.Section(
			view.Keyed("quest-1", view.Item("The waterfall").Detail("Done").On(view.Visit("/quests/1"))),
			view.Keyed("quest-2", view.Item(`Tom's "lookout" & <mill>`).On(view.Visit("/quests/2"))),
		).Title("Yours")).JSON())
}

func TestATemplateHasLaravelsHelpers(t *testing.T) {
	client := laraveltest.New(t, application(), laraveltest.Env(map[string]string{"SESSION_DRIVER": "memory"}))
	form := func(value, problem string) map[string]any {
		field := view.Field("name").Label("Name")
		if value != "" {
			field = field.Value(value)
		}
		if problem != "" {
			field = field.Error(problem)
		}
		return view.NewScreen("New quest").Children(field, view.Button("Start", view.Submit("/quests"))).JSON()
	}

	client.Get("/quests/create").AssertOK().AssertExactJSON(form("", ""))
	client.From("/quests/create").Post("/quests", url.Values{"name": {"The lookout"}}).
		AssertOK().AssertExactJSON(form("The lookout", "That one's taken"))
}

func TestATemplateThatIsntAScreenFails(t *testing.T) {
	client := laraveltest.New(t, application(), laraveltest.Env(map[string]string{"APP_DEBUG": "true"}))

	// In debug mode, the error page says what's wrong, and where.
	broken := client.Get("/broken").AssertInternalServerError()
	if says := "the screen in the view `broken`, at line 2: <item> has no `subtitel`"; !strings.Contains(html.UnescapeString(broken.Body), says) {
		t.Errorf("the error page doesn't say %q:\n%s", says, broken.Body)
	}
	client.Get("/missing").AssertInternalServerError()
}
