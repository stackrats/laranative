package view_test

import (
	"encoding/json"
	"errors"
	"reflect"
	"strings"
	"testing"

	"laranative.com/go/view"
)

// plain is what a screen sends the phone, as plain values to compare.
func plain(t *testing.T, value any) any {
	t.Helper()
	raw, err := json.Marshal(value)
	if err != nil {
		t.Fatal(err)
	}
	var out any
	if err := json.Unmarshal(raw, &out); err != nil {
		t.Fatal(err)
	}
	return out
}

func made(t *testing.T, markup string) map[string]any {
	t.Helper()
	screen, err := view.FromMarkup(markup)
	if err != nil {
		t.Fatalf("%s\n%s", err, markup)
	}
	return plain(t, screen).(map[string]any)
}

func wrong(t *testing.T, markup string) string {
	t.Helper()
	_, err := view.FromMarkup(markup)
	if err == nil {
		t.Fatalf("%s makes a screen", markup)
	}
	return err.Error()
}

func at(body any, path ...any) any {
	for _, step := range path {
		switch step := step.(type) {
		case int:
			body = body.([]any)[step]
		case string:
			body = body.(map[string]any)[step]
		}
	}
	return body
}

func TestMarkupMakesTheBuildersScreen(t *testing.T) {
	markup := `
		<!-- The places nearby -->
		<screen title="Places" refreshable>
			<action icon="add" label="Drop a waypoint" submit="/waypoints"/>
			<text muted>Where you&#x27;ve
				been.</text>
			<section title="Nearby">
				<item subtitle="1.2 km north" visit="/waypoints/1">The waterfall</item>
				<item key="lookout" subtitle="3 km east" visit="/waypoints/2">The lookout</item>
			</section>
		</screen>
	`
	built := view.NewScreen("Places").
		Action("add", "Drop a waypoint", view.Submit("/waypoints")).
		Refreshable().
		Child(view.Text("Where you've been.").Muted()).
		Child(view.Section(
			view.Item("The waterfall").Subtitle("1.2 km north").On(view.Visit("/waypoints/1")),
			view.Keyed("lookout", view.Item("The lookout").Subtitle("3 km east").On(view.Visit("/waypoints/2"))),
		).Title("Nearby"))
	if found, expected := made(t, markup), plain(t, built); !reflect.DeepEqual(found, expected) {
		t.Errorf("the markup made\n  %v\nnot the builders'\n  %v", found, expected)
	}
}

func TestWordsAreSpacedAsHTMLSpacesThem(t *testing.T) {
	screen := made(t, "<screen><text> One  two\n three <br/> four</text><button reload>Go\n  on</button></screen>")
	if text := at(screen, "body", 0, "text"); text != "One two three\nfour" {
		t.Errorf("the text is %q", text)
	}
	if label := at(screen, "body", 1, "label"); label != "Go on" {
		t.Errorf("the button's label is %q", label)
	}
	// Words either side of a tag, as a template's {{if}} leaves them, and <br> without its slash...
	screen = made(t, "<screen><text>One<br>two <br/>  three</text><item>A<menu><menu-item back>Back</menu-item></menu> B</item></screen>")
	if text := at(screen, "body", 0, "text"); text != "One\ntwo\nthree" {
		t.Errorf("the text is %q", text)
	}
	if title := at(screen, "body", 1, "title"); title != "A B" {
		t.Errorf("the item's title is %q", title)
	}
}

func TestMistakesAreNamedWithTheirLines(t *testing.T) {
	if found := wrong(t, "<screen>\n<item subtitel=\"x\">A</item>\n</screen>"); found != "line 2: <item> has no `subtitel`" {
		t.Errorf("%q", found)
	}
	if found := wrong(t, "<screen>\n\n<stack/></screen>"); !strings.HasPrefix(found, "line 3: there's no <stack>: a screen holds <text>,") {
		t.Errorf("%q", found)
	}
	for markup, says := range map[string]string{
		"<screen><button>Go</button></screen>":                    "needs an action",
		"<screen><section>Hi</section></screen>":                  "goes in a <text>",
		"<screen><text>Hi</screen>":                               "</screen> closes <text>",
		`<screen><slider name="a" min="0" max="ten"/></screen>`:   "is a number",
		"<screen><button reload destructive>Go</button></screen>": "no `confirm`",
		"<page/>": "is a <screen>",
		`<screen><text lines="-1">A</text></screen>`:                              "`lines` is a number, not \"-1\"",
		`<screen><spacer size="0x10"/></screen>`:                                  "`size` is a number",
		`<screen><spacer size="1_0"/></screen>`:                                   "`size` is a number",
		`<screen><spacer size="inf"/></screen>`:                                   "`size` is a number",
		`<screen><text muted tone="accent">A</text></screen>`:                     "one or the other",
		`<screen><item visit="/a" submit="/b">A</item></screen>`:                  "has two actions",
		`<screen><item method="put">A</item></screen>`:                            "has `method` but no action",
		`<screen><button reload prompt="Name?">Go</button></screen>`:              "no `prompt-name`",
		`<screen><button reload prompt-name="n">Go</button></screen>`:             "has `prompt-name` but no `prompt`",
		`<screen><button reload confirm="Sure?" destructive>Go</button></screen>`: "needs a `confirm-message`",
		`<screen><toggle name="a" checked="yes">A</toggle></screen>`:              "`checked` is true or false, not \"yes\"",
		`<screen><map latitude="1"/></screen>`:                                    "<map> needs both `latitude` and `longitude` to be centred",
		`<screen><stepper name="a" min="1">A</stepper></screen>`:                  "<stepper> takes `min` and `max` together",
		`<screen><richtext name="a" value="[1,"/></screen>`:                       "<richtext>'s value isn't a delta's JSON",
		`<screen><select name="a"><option value="b"/></select></screen>`:          "<option> can't be here: this takes <choice>s",
		`<screen><item a="1" b="2">A</item></screen>`:                             "<item> has no `a`, `b`",
		`<screen><item a="1" a="2">A</item></screen>`:                             "<item> has `a` twice",
		"<screen><text>A</text>":                                                  "<screen> isn't closed",
		"<screen></screen><screen></screen>":                                      "something after the <screen>",
		"Hello <screen></screen>":                                                 "text outside the <screen>",
		"<!-- just a comment -->":                                                 "line 1: there's no <screen>",
		"<screen><!-- unended</screen>":                                           "a comment that doesn't end",
		"<screen title=Places></screen>":                                          "an attribute's value goes in quotes",
		"<screen title=\"Places></screen>":                                        "an attribute's value that doesn't end",
		"<screen>< text>A</text></screen>":                                        "expected a name, not ' '",
		"</screen>":                                                               "</screen> closes nothing",
		"<screen title=\"A\"":                                                     "<screen> doesn't end",
	} {
		if found := wrong(t, markup); !strings.Contains(found, says) {
			t.Errorf("%s: %q doesn't say %q", markup, found, says)
		}
	}
	_, err := view.FromMarkup("<screen>\n  <text>A</text>\n  <item>\n    <b>bold</b></item>\n</screen>")
	var problem *view.MarkupError
	if !errors.As(err, &problem) || problem.Line != 4 || problem.Message != "<b> can't be here: this takes an <image>, <icon>, <menu> or <swipe>" {
		t.Errorf("%#v", err)
	}
	// A <screen>'s text, and a mistake after many lines...
	if found := wrong(t, "<screen>\n<text>A</text>\n<section>\n  <item>A</item>\n  B\n</section></screen>"); found != "line 3: <section> holds other parts, so its text \"B\" goes in a <text>" {
		t.Errorf("%q", found)
	}
	if found := wrong(t, "<screen>\n<text>A</text>\n</text>"); found != "line 3: </text> closes <screen>, from line 1" {
		t.Errorf("%q", found)
	}
}

func TestActionsAndTheirQuestions(t *testing.T) {
	screen := made(t, `<screen>
		<button submit="/delete" method="delete" confirm="Delete?" confirm-message="It's gone." confirm-button="Delete" destructive refresh-parent plain danger>Delete</button>
		<button visit="/next" replace confirm="Leave?" confirm-button="Leave">Next</button>
	</screen>`)
	expected := map[string]any{"type": "submit", "url": "/delete", "method": "DELETE", "refresh_parent": true,
		"confirm": map[string]any{"title": "Delete?", "message": "It's gone.", "button": "Delete", "destructive": true}}
	if on := at(screen, "body", 0, "on"); !reflect.DeepEqual(on, expected) {
		t.Errorf("the delete button does %v", on)
	}
	if confirm := at(screen, "body", 1, "on", "confirm"); !reflect.DeepEqual(confirm, map[string]any{"title": "Leave?", "button": "Leave"}) {
		t.Errorf("the next button asks %v", confirm)
	}
}

func TestTemplatesWriteWhatTheyMeanInAttributes(t *testing.T) {
	// What html/template writes for a value: its entities, read back...
	screen := made(t, `<screen title="Tom&#39;s &#34;big&#34; &lt;day&gt; &amp; night &nbsp;&#x1F600;&#65;&#x+41;&bogus; & &#xD800;">
		<toggle name="digest" checked="false">Digest</toggle>
		<toggle name="alerts" checked="true">Alerts</toggle>
		<item detail="" icon="" chevron="">Row</item>
		<button visit>Home</button>
	</screen>`)
	if title := screen["title"]; title != "Tom's \"big\" <day> & night  😀AA&bogus; & &#xD800;" {
		t.Errorf("the title is %q", title)
	}
	if value := at(screen, "body", 0, "value"); value != false {
		t.Errorf("checked=\"false\" is %v", value)
	}
	if value := at(screen, "body", 1, "value"); value != true {
		t.Errorf("checked=\"true\" is %v", value)
	}
	// ...and an empty attribute isn't there, unless it's a switch.
	if item := at(screen, "body", 2); !reflect.DeepEqual(item, map[string]any{"type": "item", "title": "Row", "chevron": true}) {
		t.Errorf("the item is %v", item)
	}
	if on := at(screen, "body", 3, "on"); !reflect.DeepEqual(on, map[string]any{"type": "visit", "url": ""}) {
		t.Errorf("the button does %v", on)
	}
}

func TestNumbersAreReadAsRustReadsThem(t *testing.T) {
	screen := made(t, `<screen>
		<text lines="+2">A</text>
		<grid columns=" 0 "><text>B</text></grid>
		<spacer size="1e1"/>
		<countdown until="-5"/>
		<stepper name="n" value="+3" min="-1" max="9">N</stepper>
		<pager value="2"><text>C</text></pager>
	</screen>`)
	for _, number := range []struct {
		path     []any
		expected float64
	}{
		{[]any{"body", 0, "lines"}, 2},
		{[]any{"body", 1, "columns"}, 1},
		{[]any{"body", 2, "size"}, 10},
		{[]any{"body", 3, "until"}, -5},
		{[]any{"body", 4, "value"}, 3},
		{[]any{"body", 4, "min"}, -1},
		{[]any{"body", 5, "value"}, 2},
	} {
		if found := at(screen, number.path...); found != number.expected {
			t.Errorf("%v is %v, not %v", number.path, found, number.expected)
		}
	}
}

func TestADeltaGoesAsItsWritten(t *testing.T) {
	screen, err := view.FromMarkup(`<screen>
		<richtext name="s" value='[{"insert": "x", "n": 12345678901234567890}]'/>
		<richtext name="t" value="null"/>
	</screen>`)
	if err != nil {
		t.Fatal(err)
	}
	encoded, err := json.Marshal(screen)
	if err != nil {
		t.Fatal(err)
	}
	// A delta's JSON goes as it's written, its numbers whole...
	if !strings.Contains(string(encoded), `"value":[{"insert":"x","n":12345678901234567890}]`) {
		t.Errorf("%s doesn't have the delta as it's written", encoded)
	}
	// ...and a null is no value, as Laravel Rust's nodes leave their nulls out.
	if strings.Contains(string(encoded), `null`) {
		t.Errorf("%s has a null", encoded)
	}
}
