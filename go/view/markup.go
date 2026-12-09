package view

// Native screens written as markup, as a view is: a template in resources/views that renders to a
// <screen>, whose elements are the builders' nodes and whose attributes are their methods. It's
// Laravel Rust's markup (laranative::view::markup), read the same way, so the same markup makes
// the same screen in either.

import (
	"bytes"
	"encoding/json"
	"fmt"
	"math"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"
)

// MarkupError is what's wrong with a screen's markup, and where.
type MarkupError struct {
	// Line is the line it's on, from 1.
	Line int
	// Message says what's wrong.
	Message string
}

func (e *MarkupError) Error() string { return fmt.Sprintf("line %d: %s", e.Line, e.Message) }

func markupError(line int, format string, args ...any) *MarkupError {
	return &MarkupError{Line: line, Message: fmt.Sprintf(format, args...)}
}

// FromMarkup is the screen markup describes: a <screen>, whose elements are the builders' nodes,
// named as they are, and whose attributes are their methods. [Template] renders it from a view.
//
//	<screen title="Quests" accent="#7c3aed" refreshable>
//	    <action icon="qr" label="Scan to join" submit="/join/scan"/>
//	    <text muted>Find the checkpoints before time runs out.</text>
//	    <section title="Your quests">
//	        {{range .Quests}}
//	        <item key="quest-{{.ID}}" icon="map" subtitle="{{.Found}} found"
//	              visit="/quests/{{.ID}}">{{.Name}}</item>
//	        {{end}}
//	    </section>
//	    <button icon="add" full-width submit="/quests">Start a quest</button>
//	</screen>
//
// A node's text, between its tags, is what it says: a text's words, a button's label, an item's
// title. Attributes without a value, such as muted or refreshable, are switches; ="true" and
// ="false" say so too, as checked="{{.Digest}}" renders. An attribute left empty, as
// detail="{{if .Pinned}}Pinned{{end}}" is for a row that isn't, isn't there. A tap's action is an
// attribute too: visit, submit or open with a URL, or back or reload, with method, replace, push,
// refresh-parent, sheet, tab, and confirm (its question), confirm-message, confirm-button and
// destructive to ask first. Any node takes a key, as [Keyed] gives one. A screen's top bar buttons
// are <action>s, its floating button a <floating>, and its tab bar a <tab-bar> of
// <tab-item icon="map" url="/">Quests</tab-item>s.
//
// Each node is made with its builder, so markup and code make the same screen. An element or
// attribute that isn't one is an error, a [*MarkupError] naming it and its line, rather than
// something left out.
func FromMarkup(markup string) (screen Screen, err error) {
	root, err := parse(markup)
	if err != nil {
		return Screen{}, err
	}
	// What's wrong is found deep in the screen's nodes, and comes back up from there at once.
	defer func() {
		if found := recover(); found != nil {
			wrong, ok := found.(*MarkupError)
			if !ok {
				panic(found)
			}
			screen, err = Screen{}, wrong
		}
	}()
	return screenOf(root), nil
}

// element is an element, as written.
type element struct {
	name       string
	line       int
	attributes []attribute
	children   []content
}

// attribute is one of an element's attributes: its value, or nil for a switch, as <text muted>.
type attribute struct {
	name  string
	value *string
}

// content is one of the things an element holds: an element, text, or a <br/> in its text.
type content struct {
	element *element
	text    string
	br      bool
}

// screenOf is the screen root, a <screen>, describes.
func screenOf(root *element) Screen {
	if root.name != "screen" {
		panic(markupError(root.line, "a screen's markup is a <screen>, not a <%s>", root.name))
	}
	a := attributesOf(root)
	title, _ := a.text("title")
	screen := NewScreen(title)
	if accent, ok := a.text("accent"); ok {
		screen = screen.Accent(accent)
	}
	if background, ok := a.text("background"); ok {
		screen = screen.Background(background)
	}
	if message, ok := a.text("message"); ok {
		screen = screen.Message(message)
	}
	if a.flag("refreshable") {
		screen = screen.Refreshable()
	}
	if a.flag("dark") {
		screen = screen.Dark()
	}
	if a.flag("light") {
		screen = screen.Light()
	}
	a.done()

	for _, child := range elements(root) {
		switch child.name {
		case "action", "floating":
			a := attributesOf(child)
			icon := a.required("icon")
			label := a.required("label")
			on := a.requiredAction()
			a.done()
			if child.name == "action" {
				screen = screen.Action(icon, label, on)
			} else {
				screen = screen.Floating(icon, label, on)
			}
		case "reload-on":
			a := attributesOf(child)
			screen = screen.ReloadOn(a.required("event"))
			a.done()
		case "tab-bar":
			attributesOf(child).done()
			screen = screen.TabBar(tabItems(child)...)
		case "message-action":
			a := attributesOf(child)
			label := a.textOr("label", words(child))
			on := a.requiredAction()
			a.done()
			screen = screen.MessageAction(label, on)
		case "search":
			a := attributesOf(child)
			field := Search(a.required("name"))
			if placeholder, ok := a.text("placeholder"); ok {
				field = field.Placeholder(placeholder)
			}
			if value, ok := a.text("value"); ok {
				field = field.Value(value)
			}
			a.done()
			screen = screen.Search(field)
		default:
			screen = screen.Child(nodeOf(child))
		}
	}
	return screen
}

// nodeOf is the node an element is, made with its builder.
func nodeOf(e *element) Node {
	a := attributesOf(e)
	key, keyed := a.text("key")
	var node Node
	switch e.name {
	case "text":
		n := Text(words(e))
		switch a.style() {
		case "title":
			n = n.Title()
		case "headline":
			n = n.Headline()
		case "caption":
			n = n.Caption()
		}
		if tone, ok := a.tone(); ok {
			n = n.Tone(tone)
		}
		if a.flag("center") {
			n = n.Center()
		}
		if a.flag("bold") {
			n = n.Bold()
		}
		if lines, ok := number(a, "lines", unsigned32); ok {
			n = n.Lines(lines)
		}
		if a.flag("animated") {
			n = n.Animated()
		}
		if a.flag("markdown") {
			n = n.Markdown()
		}
		node = n
	case "countdown", "stopwatch":
		var n ClockNode
		if e.name == "countdown" {
			n = Countdown(requiredNumber(a, "until", signed))
		} else {
			n = Stopwatch(requiredNumber(a, "since", signed))
		}
		if done, ok := a.text("done"); ok {
			n = n.Done(done)
		}
		switch a.style() {
		case "title":
			n = n.Title()
		case "headline":
			n = n.Headline()
		case "caption":
			n = n.Caption()
		}
		if tone, ok := a.tone(); ok {
			n = n.Tone(tone)
		}
		if a.flag("center") {
			n = n.Center()
		}
		if a.flag("bold") {
			n = n.Bold()
		}
		node = n
	case "image":
		n := imageOf(a)
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		node = n
	case "map":
		n := Map()
		latitude, hasLatitude := number(a, "latitude", decimal)
		longitude, hasLongitude := number(a, "longitude", decimal)
		switch {
		case hasLatitude && hasLongitude:
			n = n.Center(latitude, longitude)
		case hasLatitude || hasLongitude:
			a.fail("needs both `latitude` and `longitude` to be centred")
		}
		if zoom, ok := number(a, "zoom", decimal); ok {
			n = n.Zoom(zoom)
		}
		if height, ok := number(a, "height", decimal); ok {
			n = n.Height(height)
		}
		for _, child := range elements(e) {
			if child.name != "pin" {
				panic(unexpected(child, "<pin>s"))
			}
			pinned := attributesOf(child)
			marker := Pin(requiredNumber(pinned, "latitude", decimal), requiredNumber(pinned, "longitude", decimal))
			if title, ok := pinned.text("title"); ok {
				marker = marker.Title(title)
			} else if title := words(child); title != "" {
				marker = marker.Title(title)
			}
			if subtitle, ok := pinned.text("subtitle"); ok {
				marker = marker.Subtitle(subtitle)
			}
			if on, ok := pinned.action(); ok {
				marker = marker.On(on)
			}
			pinned.done()
			n = n.Pin(marker)
		}
		node = n
	case "video":
		n := Video(a.required("src"))
		if aspect, ok := number(a, "aspect", decimal); ok {
			n = n.Aspect(aspect)
		}
		if a.flag("autoplay") {
			n = n.Autoplay()
		}
		if a.flag("muted") {
			n = n.Muted()
		}
		if a.flag("loop") {
			n = n.Loops()
		}
		node = n
	case "grid":
		n := Grid(nodes(e)...)
		if columns, ok := number(a, "columns", unsigned32); ok {
			n = n.Columns(columns)
		}
		if spacing, ok := number(a, "spacing", decimal); ok {
			n = n.Spacing(spacing)
		}
		node = n
	case "icon":
		node = iconOf(a)
	case "row":
		n := Row(nodes(e)...)
		if spacing, ok := number(a, "spacing", decimal); ok {
			n = n.Spacing(spacing)
		}
		if a.flag("top") {
			n = n.Top()
		}
		node = n
	case "column":
		n := Column(nodes(e)...)
		if spacing, ok := number(a, "spacing", decimal); ok {
			n = n.Spacing(spacing)
		}
		if a.flag("center") {
			n = n.Center()
		}
		if padding, ok := number(a, "padding", decimal); ok {
			n = n.Padding(padding)
		}
		node = n
	case "card":
		n := Card(nodes(e)...)
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		node = n
	case "section":
		n := Section(nodes(e)...)
		if title, ok := a.text("title"); ok {
			n = n.Title(title)
		}
		if footer, ok := a.text("footer"); ok {
			n = n.Footer(footer)
		}
		if more, ok := a.text("more"); ok {
			n = n.More(more)
		}
		node = n
	case "item":
		n := Item(a.textOr("title", words(e)))
		if subtitle, ok := a.text("subtitle"); ok {
			n = n.Subtitle(subtitle)
		}
		if detail, ok := a.text("detail"); ok {
			n = n.Detail(detail)
		}
		if name, ok := a.text("icon"); ok {
			n = n.Icon(name)
		}
		if chevron, ok := a.boolean("chevron"); ok {
			n = n.Chevron(chevron)
		}
		if a.flag("danger") {
			n = n.Danger()
		}
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		for _, child := range parts(e) {
			switch child.name {
			case "image":
				b := attributesOf(child)
				n = n.Image(imageOf(b))
				b.done()
			case "icon":
				b := attributesOf(child)
				n = n.Icon(b.required("name"))
				b.done()
			case "menu":
				attributesOf(child).done()
				n = n.Menu(menuItems(child)...)
			case "swipe":
				attributesOf(child).done()
				n = n.Swipe(menuItems(child)...)
			default:
				panic(unexpected(child, "an <image>, <icon>, <menu> or <swipe>"))
			}
		}
		node = n
	case "button":
		node = buttonOf(e, a)
	case "field":
		n := Field(a.required("name"))
		if label, ok := a.text("label"); ok {
			n = n.Label(label)
		}
		if value, ok := a.text("value"); ok {
			n = n.Value(value)
		}
		if placeholder, ok := a.text("placeholder"); ok {
			n = n.Placeholder(placeholder)
		}
		if problem, ok := a.text("error"); ok {
			n = n.Error(problem)
		}
		if a.flag("email") {
			n = n.Email()
		}
		if a.flag("number") {
			n = n.Number()
		}
		if a.flag("password") {
			n = n.Password()
		}
		if a.flag("secret") {
			n = n.Secret()
		}
		if a.flag("multiline") {
			n = n.Multiline()
		}
		if a.flag("url") {
			n = n.URL()
		}
		if a.flag("phone") {
			n = n.Phone()
		}
		node = n
	case "richtext":
		n := RichText(a.required("name"))
		if value, ok := a.text("value"); ok {
			delta, err := deltaOf(value)
			if err != nil {
				panic(markupError(e.line, "<richtext>'s value isn't a delta's JSON: %v", err))
			}
			// A null is no value, as Laravel Rust's nodes leave their nulls out.
			if string(delta) != "null" {
				n = n.Value(delta)
			}
		}
		if placeholder, ok := a.text("placeholder"); ok {
			n = n.Placeholder(placeholder)
		}
		if problem, ok := a.text("error"); ok {
			n = n.Error(problem)
		}
		if save, ok := a.action(); ok {
			n = n.Save(save)
		}
		node = n
	case "toggle":
		name := a.required("name")
		label := a.textOr("label", words(e))
		n := Toggle(name, label, a.flag("checked"))
		if subtitle, ok := a.text("subtitle"); ok {
			n = n.Subtitle(subtitle)
		}
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		node = n
	case "spacer":
		n := Spacer()
		if size, ok := number(a, "size", decimal); ok {
			n = n.Size(size)
		}
		node = n
	case "divider":
		node = Divider()
	case "badge":
		n := Badge(words(e))
		if tone, ok := a.tone(); ok {
			n = n.Tone(tone)
		}
		node = n
	case "empty":
		n := Empty(a.textOr("title", words(e)))
		if name, ok := a.text("icon"); ok {
			n = n.Icon(name)
		}
		if message, ok := a.text("message"); ok {
			n = n.Message(message)
		}
		for _, child := range parts(e) {
			if child.name != "button" {
				panic(unexpected(child, "a <button>"))
			}
			b := attributesOf(child)
			n = n.Button(buttonOf(child, b))
			b.done()
		}
		node = n
	case "select":
		n := Select(a.required("name"), choices(e)...)
		if label, ok := a.text("label"); ok {
			n = n.Label(label)
		}
		if value, ok := a.text("value"); ok {
			n = n.Value(value)
		}
		if placeholder, ok := a.text("placeholder"); ok {
			n = n.Placeholder(placeholder)
		}
		if problem, ok := a.text("error"); ok {
			n = n.Error(problem)
		}
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		node = n
	case "segmented":
		n := Segmented(a.required("name"), choices(e)...)
		if value, ok := a.text("value"); ok {
			n = n.Value(value)
		}
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		node = n
	case "checkbox":
		name := a.required("name")
		label := a.textOr("label", words(e))
		n := Checkbox(name, label, a.flag("checked"))
		if subtitle, ok := a.text("subtitle"); ok {
			n = n.Subtitle(subtitle)
		}
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		node = n
	case "radio":
		n := Radio(a.required("name"), choices(e)...)
		if value, ok := a.text("value"); ok {
			n = n.Value(value)
		}
		if problem, ok := a.text("error"); ok {
			n = n.Error(problem)
		}
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		node = n
	case "slider":
		n := Slider(a.required("name"), requiredNumber(a, "min", decimal), requiredNumber(a, "max", decimal))
		if value, ok := number(a, "value", decimal); ok {
			n = n.Value(value)
		}
		if step, ok := number(a, "step", decimal); ok {
			n = n.Step(step)
		}
		if label, ok := a.text("label"); ok {
			n = n.Label(label)
		}
		if unit, ok := a.text("unit"); ok {
			n = n.Unit(unit)
		}
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		node = n
	case "stepper":
		name := a.required("name")
		label := a.textOr("label", words(e))
		value, _ := number(a, "value", signed)
		n := Stepper(name, label, int(value))
		least, hasLeast := number(a, "min", signed)
		most, hasMost := number(a, "max", signed)
		switch {
		case hasLeast && hasMost:
			n = n.Range(int(least), int(most))
		case hasLeast || hasMost:
			panic(markupError(e.line, "<stepper> takes `min` and `max` together"))
		}
		if step, ok := number(a, "step", signed); ok {
			n = n.Step(int(step))
		}
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		node = n
	case "date":
		n := Date(a.required("name"))
		if a.flag("time") {
			n = n.Time()
		}
		if a.flag("date-time") {
			n = n.DateTime()
		}
		if label, ok := a.text("label"); ok {
			n = n.Label(label)
		}
		if value, ok := a.text("value"); ok {
			n = n.Value(value)
		}
		if least, ok := a.text("min"); ok {
			n = n.Min(least)
		}
		if most, ok := a.text("max"); ok {
			n = n.Max(most)
		}
		if problem, ok := a.text("error"); ok {
			n = n.Error(problem)
		}
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		node = n
	case "chips":
		n := Chips(a.required("name"), choices(e)...)
		if selected, ok := a.text("selected"); ok {
			var values []string
			for _, value := range strings.Split(selected, ",") {
				if value = strings.TrimSpace(value); value != "" {
					values = append(values, value)
				}
			}
			n = n.Selected(values...)
		}
		if a.flag("single") {
			n = n.Single()
		}
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		node = n
	case "progress", "spinner":
		var n ProgressNode
		if e.name == "spinner" {
			n = Spinner()
		} else {
			n = Progress(requiredNumber(a, "value", decimal))
		}
		if label, ok := a.text("label"); ok {
			n = n.Label(label)
		} else if label := words(e); label != "" {
			n = n.Label(label)
		}
		if a.flag("circle") {
			n = n.Circle()
		}
		if tone, ok := a.tone(); ok {
			n = n.Tone(tone)
		}
		node = n
	case "disclosure":
		n := Disclosure(a.required("title"), nodes(e)...)
		if subtitle, ok := a.text("subtitle"); ok {
			n = n.Subtitle(subtitle)
		}
		if a.flag("open") {
			n = n.Open()
		}
		node = n
	case "tabs":
		var panes []TabPane
		for _, child := range elements(e) {
			if child.name != "tab" {
				panic(unexpected(child, "a <tab>"))
			}
			panes = append(panes, tabOf(child))
		}
		n := Tabs(panes...)
		if name, ok := a.text("name"); ok {
			n = n.Name(name)
		}
		if value, ok := a.text("value"); ok {
			n = n.Value(value)
		}
		if on, ok := a.action(); ok {
			n = n.On(on)
		}
		node = n
	case "pager":
		n := Pager(nodes(e)...)
		if name, ok := a.text("name"); ok {
			n = n.Name(name)
		}
		if page, ok := number(a, "value", unsigned); ok {
			n = n.Value(page)
		}
		if height, ok := number(a, "height", decimal); ok {
			n = n.Height(height)
		}
		node = n
	case "menu":
		n := Menu(a.textOr("label", ""), menuItems(e)...)
		if name, ok := a.text("icon"); ok {
			n = n.Icon(name)
		}
		node = n
	default:
		panic(markupError(e.line, "there's no <%s>: %s", e.name, knownNodes))
	}
	a.done()
	if keyed {
		return Keyed(key, node)
	}
	return node
}

const knownNodes = "a screen holds <text>, <countdown>, <stopwatch>, <image>, <icon>, <row>, <column>, " +
	"<card>, <section>, <grid>, <item>, <button>, <field>, <richtext>, <toggle>, <spacer>, <divider>, " +
	"<badge>, <empty>, <select>, <segmented>, <checkbox>, <radio>, <slider>, <stepper>, <date>, <chips>, " +
	"<progress>, <spinner>, <disclosure>, <tabs>, <pager>, <menu>, <map> and <video>, and <action>, " +
	"<floating>, <reload-on>, <search>, <tab-bar> and <message-action> for itself"

func unexpected(e *element, wanted string) *MarkupError {
	return markupError(e.line, "<%s> can't be here: this takes %s", e.name, wanted)
}

func imageOf(a *attributes) ImageNode {
	n := Image(a.required("src"))
	if height, ok := number(a, "height", decimal); ok {
		n = n.Height(height)
	}
	if aspect, ok := number(a, "aspect", decimal); ok {
		n = n.Aspect(aspect)
	}
	if a.flag("contain") {
		n = n.Contain()
	}
	if corner, ok := number(a, "corner", decimal); ok {
		n = n.Corner(corner)
	}
	if a.flag("circle") {
		n = n.Circle()
	}
	if alt, ok := a.text("alt"); ok {
		n = n.Alt(alt)
	}
	return n
}

func iconOf(a *attributes) IconNode {
	n := Icon(a.required("name"))
	if size, ok := number(a, "size", decimal); ok {
		n = n.Size(size)
	}
	if tone, ok := a.tone(); ok {
		n = n.Tone(tone)
	}
	if label, ok := a.text("label"); ok {
		n = n.Label(label)
	}
	return n
}

func buttonOf(e *element, a *attributes) ButtonNode {
	label := a.textOr("label", words(e))
	n := Button(label, a.requiredAction())
	if name, ok := a.text("icon"); ok {
		n = n.Icon(name)
	}
	if a.flag("tonal") {
		n = n.Tonal()
	}
	if a.flag("outlined") {
		n = n.Outlined()
	}
	if a.flag("plain") {
		n = n.Plain()
	}
	if a.flag("danger") {
		n = n.Danger()
	}
	if a.flag("full-width") {
		n = n.FullWidth()
	}
	return n
}

// deltaOf is a rich text's value, a delta's JSON, as it's written: its numbers as they are.
func deltaOf(value string) (json.RawMessage, error) {
	var compact bytes.Buffer
	if err := json.Compact(&compact, []byte(value)); err != nil {
		return nil, err
	}
	return json.RawMessage(compact.Bytes()), nil
}

func choices(e *element) []ChoiceOption {
	var found []ChoiceOption
	for _, child := range elements(e) {
		if child.name != "choice" {
			panic(unexpected(child, "<choice>s"))
		}
		a := attributesOf(child)
		value := a.required("value")
		option := Choice(value, a.textOr("label", words(child)))
		if subtitle, ok := a.text("subtitle"); ok {
			option = option.Subtitle(subtitle)
		}
		if name, ok := a.text("icon"); ok {
			option = option.Icon(name)
		}
		a.done()
		found = append(found, option)
	}
	return found
}

func tabOf(e *element) TabPane {
	a := attributesOf(e)
	value := a.required("value")
	label := a.required("label")
	pane := Tab(value, label, nodes(e)...)
	if name, ok := a.text("icon"); ok {
		pane = pane.Icon(name)
	}
	a.done()
	return pane
}

// tabItems are a <tab-bar>'s tabs: <tab-item icon="map" url="/">Quests</tab-item>.
func tabItems(e *element) []TabBarItem {
	var found []TabBarItem
	for _, child := range elements(e) {
		if child.name != "tab-item" {
			panic(unexpected(child, "<tab-item>s"))
		}
		a := attributesOf(child)
		label := a.textOr("label", words(child))
		tab := TabItem(a.required("icon"), label, a.required("url"))
		if badge, ok := a.text("badge"); ok {
			tab = tab.Badge(badge)
		}
		if a.flag("selected") {
			tab = tab.Selected()
		}
		a.done()
		found = append(found, tab)
	}
	return found
}

func menuItems(e *element) []MenuEntry {
	var found []MenuEntry
	for _, child := range elements(e) {
		if child.name != "menu-item" {
			panic(unexpected(child, "<menu-item>s"))
		}
		a := attributesOf(child)
		label := a.textOr("label", words(child))
		entry := MenuItem(label, a.requiredAction())
		if name, ok := a.text("icon"); ok {
			entry = entry.Icon(name)
		}
		if a.flag("danger") {
			entry = entry.Danger()
		}
		a.done()
		found = append(found, entry)
	}
	return found
}

// nodes are the nodes e holds.
func nodes(e *element) []Node {
	var found []Node
	for _, child := range elements(e) {
		found = append(found, nodeOf(child))
	}
	return found
}

// parts are the elements e holds, beside its words: an item's menu, say, beside its title.
func parts(e *element) []*element {
	var found []*element
	for _, child := range e.children {
		if child.element != nil {
			found = append(found, child.element)
		}
	}
	return found
}

// elements are the elements e holds; text between them is a mistake, as there's nowhere for it.
func elements(e *element) []*element {
	var found []*element
	for _, child := range e.children {
		switch {
		case child.element != nil:
			found = append(found, child.element)
		case child.br:
		case strings.TrimSpace(child.text) != "":
			panic(markupError(e.line, "<%s> holds other parts, so its text \"%s\" goes in a <text>",
				e.name, strings.TrimSpace(child.text)))
		}
	}
	return found
}

// words are what e says, between its tags: its text, each run of spaces and line breaks one
// space, as HTML has it, and <br/> a new line.
func words(e *element) string {
	var out []byte
	// spaced is whether what's next follows on as it is: at the start, or after a space or a line.
	spaced := func() bool {
		return len(out) == 0 || out[len(out)-1] == ' ' || out[len(out)-1] == '\n'
	}
	for _, child := range e.children {
		switch {
		case child.element != nil:
		case child.br:
			for len(out) > 0 && out[len(out)-1] == ' ' {
				out = out[:len(out)-1]
			}
			out = append(out, '\n')
		default:
			text := child.text
			first, _ := utf8.DecodeRuneInString(text)
			last, _ := utf8.DecodeLastRuneInString(text)
			for index, word := range strings.Fields(text) {
				if (index > 0 || text != "" && unicode.IsSpace(first)) && !spaced() {
					out = append(out, ' ')
				}
				out = append(out, word...)
			}
			if text != "" && unicode.IsSpace(last) && !spaced() {
				out = append(out, ' ')
			}
		}
	}
	return strings.TrimSpace(string(out))
}

// modifiers say how an action goes, so aren't anything without one.
var modifiers = []string{
	"method",
	"replace",
	"push",
	"refresh-parent",
	"sheet",
	"tab",
	"prompt",
	"prompt-name",
	"prompt-message",
	"prompt-placeholder",
	"prompt-value",
	"prompt-button",
	"confirm",
	"confirm-message",
	"confirm-button",
	"destructive",
}

// attributes are an element's attributes, taken as they're read; any left over weren't its.
type attributes struct {
	element *element
	taken   []bool
}

func attributesOf(e *element) *attributes {
	return &attributes{element: e, taken: make([]bool, len(e.attributes))}
}

// fail stops reading the markup at the element, with what's wrong with it.
func (a *attributes) fail(format string, args ...any) {
	panic(markupError(a.element.line, "<%s> %s", a.element.name, fmt.Sprintf(format, args...)))
}

// take is the attribute name's value, nil for a switch, as <text muted>, and whether it's there.
func (a *attributes) take(name string) (*string, bool) {
	for index, attribute := range a.element.attributes {
		if attribute.name == name {
			a.taken[index] = true
			return attribute.value, true
		}
	}
	return nil, false
}

// text is the attribute name's text. Left empty, it's as if it weren't there, as a template writes
// detail="{{if .Pinned}}Pinned{{end}}" for a row that isn't.
func (a *attributes) text(name string) (string, bool) {
	value, _ := a.take(name)
	if value == nil || *value == "" {
		return "", false
	}
	return *value, true
}

// textOr is the attribute name's text, or otherwise.
func (a *attributes) textOr(name, otherwise string) string {
	if value, ok := a.text(name); ok {
		return value
	}
	return otherwise
}

func (a *attributes) required(name string) string {
	value, ok := a.text(name)
	if !ok {
		a.fail("needs a `%s`", name)
	}
	return value
}

// flag is a switch: there, or ="true", is on; ="false", or not there, is off.
func (a *attributes) flag(name string) bool {
	on, _ := a.boolean(name)
	return on
}

// boolean is the switch name, and whether it's there.
func (a *attributes) boolean(name string) (on, ok bool) {
	value, there := a.take(name)
	switch {
	case !there:
		return false, false
	case value == nil, *value == "", *value == "true":
		return true, true
	case *value == "false":
		return false, true
	}
	a.fail("`%s` is true or false, not \"%s\"", name, *value)
	return false, false
}

// style is a text's style: one of title, headline and caption, written as switches.
func (a *attributes) style() string {
	style := ""
	for _, name := range []string{"title", "headline", "caption"} {
		if a.flag(name) {
			style = name
		}
	}
	return style
}

// tone is tone="accent", or muted as a switch.
func (a *attributes) tone() (Tone, bool) {
	muted := a.flag("muted")
	name, ok := a.text("tone")
	if !ok {
		return Muted, muted
	}
	if muted {
		a.fail("is `muted` and has a `tone`: one or the other")
	}
	switch name {
	case "default":
		return Default, true
	case "muted", "accent", "danger", "success", "warning":
		return Tone(name), true
	}
	a.fail("`tone` is default, muted, accent, danger, success or warning, not \"%s\"", name)
	return Default, false
}

// action is what a tap does: visit, submit or open a URL, or back or reload, and how.
func (a *attributes) action() (Action, bool) {
	var found []Action
	for _, kind := range []struct {
		name string
		make func(string) Action
	}{{"visit", Visit}, {"submit", Submit}, {"open", Open}} {
		if url, ok := a.take(kind.name); ok {
			if url == nil {
				url = new(string)
			}
			found = append(found, kind.make(*url))
		}
	}
	if a.flag("back") {
		found = append(found, Back())
	}
	if a.flag("reload") {
		found = append(found, Reload())
	}
	var on Action
	switch len(found) {
	case 0:
		for _, modifier := range modifiers {
			if _, ok := a.take(modifier); ok {
				a.fail("has `%s` but no action: visit, submit, open, back or reload", modifier)
			}
		}
		return Action{}, false
	case 1:
		on = found[0]
	default:
		a.fail("has two actions: one of visit, submit, open, back or reload")
	}
	if method, ok := a.text("method"); ok {
		on = on.Method(method)
	}
	if a.flag("replace") {
		on = on.Replace()
	}
	if a.flag("push") {
		on = on.Push()
	}
	if a.flag("refresh-parent") {
		on = on.RefreshParent()
	}
	if a.flag("sheet") {
		on = on.Sheet()
	}
	if a.flag("tab") {
		on = on.Tab()
	}
	// An answer in words, first: prompt asks, and prompt-name names the answer...
	question, asking := a.text("prompt")
	name, named := a.text("prompt-name")
	switch {
	case asking && named:
		asked := Prompt(question, name)
		if message, ok := a.text("prompt-message"); ok {
			asked = asked.Message(message)
		}
		if placeholder, ok := a.text("prompt-placeholder"); ok {
			asked = asked.Placeholder(placeholder)
		}
		if value, ok := a.text("prompt-value"); ok {
			asked = asked.Value(value)
		}
		if button, ok := a.text("prompt-button"); ok {
			asked = asked.Button(button)
		}
		on = on.Prompt(asked)
	case asking:
		a.fail("has a `prompt` but no `prompt-name`, which the answer is sent as")
	default:
		for _, option := range []string{"prompt-name", "prompt-message", "prompt-placeholder", "prompt-value", "prompt-button"} {
			if _, ok := a.take(option); ok {
				a.fail("has `%s` but no `prompt`, the question it asks", option)
			}
		}
	}
	// ...then a question to answer yes or no.
	destructive := a.flag("destructive")
	title, confirming := a.text("confirm")
	if !confirming {
		for _, option := range []string{"confirm-message", "confirm-button"} {
			if _, ok := a.take(option); ok {
				a.fail("has `%s` but no `confirm`, the question it asks", option)
			}
		}
		if destructive {
			a.fail("is `destructive` but has no `confirm`, the question it asks")
		}
		return on, true
	}
	// Without a confirm-button, the phone's "OK", in its language...
	button := a.textOr("confirm-button", "")
	message, explained := a.text("confirm-message")
	switch {
	case explained && destructive:
		return on.ConfirmDestructive(title, message, button), true
	case !explained && !destructive:
		return on.Confirm(title, button), true
	case explained:
		a.fail("has a `confirm-message`, which only a `destructive` question has")
	default:
		a.fail("is `destructive`: it needs a `confirm-message` to say what's lost")
	}
	return on, true
}

func (a *attributes) requiredAction() Action {
	on, ok := a.action()
	if !ok {
		a.fail("needs an action: visit, submit, open, back or reload")
	}
	return on
}

// done fails on an attribute nothing took: a mistake, as subtitel, rather than something left out.
func (a *attributes) done() {
	var left []string
	for index, attribute := range a.element.attributes {
		if !a.taken[index] {
			left = append(left, "`"+attribute.name+"`")
		}
	}
	if len(left) > 0 {
		a.fail("has no %s", strings.Join(left, ", "))
	}
}

// number is the attribute name's number, if it has one, as read reads it.
func number[T any](a *attributes, name string, read func(string) (T, bool)) (T, bool) {
	value, ok := a.text(name)
	if !ok {
		var none T
		return none, false
	}
	found, ok := read(strings.TrimSpace(value))
	if !ok {
		a.fail("`%s` is a number, not \"%s\"", name, value)
	}
	return found, true
}

func requiredNumber[T any](a *attributes, name string, read func(string) (T, bool)) T {
	found, ok := number(a, name, read)
	if !ok {
		a.fail("needs a `%s`", name)
	}
	return found
}

// The numbers attributes are, read as Laravel Rust reads its builders' types: decimal is its f32
// and f64, signed its i64, and unsigned32 and unsigned its u32 and usize.

// decimal is a number such as 1.5, -2 or 1e3. Go's ParseFloat reads hex, and _ between digits,
// which Rust doesn't; and Go's JSON can't write the infinities and NaN that Rust's writes as null,
// so they aren't numbers here.
func decimal(text string) (float64, bool) {
	if strings.ContainsAny(text, "xX_") {
		return 0, false
	}
	found, err := strconv.ParseFloat(text, 64)
	return found, err == nil && !math.IsInf(found, 0) && !math.IsNaN(found)
}

func signed(text string) (int64, bool) {
	found, err := strconv.ParseInt(text, 10, 64)
	return found, err == nil
}

func unsigned32(text string) (int, bool) {
	found, err := strconv.ParseUint(withoutPlus(text), 10, 32)
	return int(found), err == nil
}

func unsigned(text string) (int, bool) {
	found, err := strconv.ParseUint(withoutPlus(text), 10, 64)
	return int(found), err == nil && found <= math.MaxInt
}

// withoutPlus is text without the + Rust reads before an unsigned number and Go doesn't.
func withoutPlus(text string) string {
	return strings.TrimPrefix(text, "+")
}

// parse is the element markup is: its first, outside comments and whitespace.
func parse(markup string) (*element, error) {
	p := &parser{source: markup}
	var stack []*element
	var root *element
	// add puts what's read in the element open around it, or makes it the root.
	add := func(e *element) {
		if len(stack) > 0 {
			parent := stack[len(stack)-1]
			parent.children = append(parent.children, content{element: e})
		} else {
			root = e
		}
	}
	// br puts a <br/> in the text of the element open around it; outside one, it's nothing.
	br := func() {
		if len(stack) > 0 {
			parent := stack[len(stack)-1]
			parent.children = append(parent.children, content{br: true})
		}
	}

	for p.at < len(markup) && root == nil {
		rest := markup[p.at:]
		switch {
		case strings.HasPrefix(rest, "<!--"):
			end := strings.Index(rest, "-->")
			if end < 0 {
				return nil, p.error("a comment that doesn't end")
			}
			p.at += end + 3
		case strings.HasPrefix(rest, "</"):
			line := p.line()
			p.at += 2
			name, err := p.name()
			if err != nil {
				return nil, err
			}
			p.skipSpace()
			if err := p.expect('>'); err != nil {
				return nil, err
			}
			if len(stack) == 0 {
				return nil, markupError(line, "</%s> closes nothing", name)
			}
			open := stack[len(stack)-1]
			stack = stack[:len(stack)-1]
			if open.name != name {
				return nil, markupError(line, "</%s> closes <%s>, from line %d", name, open.name, open.line)
			}
			add(open)
		case strings.HasPrefix(rest, "<"):
			line := p.line()
			p.at++
			name, err := p.name()
			if err != nil {
				return nil, err
			}
			var attributes []attribute
			for {
				p.skipSpace()
				rest := markup[p.at:]
				if strings.HasPrefix(rest, "/>") {
					p.at += 2
					if name == "br" {
						br()
					} else {
						add(&element{name: name, line: line, attributes: attributes})
					}
					break
				}
				if strings.HasPrefix(rest, ">") {
					p.at++
					if name == "br" {
						br()
					} else {
						stack = append(stack, &element{name: name, line: line, attributes: attributes})
					}
					break
				}
				if rest == "" {
					return nil, markupError(line, "<%s> doesn't end", name)
				}
				attributeName, err := p.name()
				if err != nil {
					return nil, err
				}
				p.skipSpace()
				var value *string
				if strings.HasPrefix(markup[p.at:], "=") {
					p.at++
					p.skipSpace()
					quoted, err := p.quoted()
					if err != nil {
						return nil, err
					}
					value = &quoted
				}
				for _, existing := range attributes {
					if existing.name == attributeName {
						return nil, markupError(line, "<%s> has `%s` twice", name, attributeName)
					}
				}
				attributes = append(attributes, attribute{name: attributeName, value: value})
			}
		default:
			end := strings.IndexByte(rest, '<')
			if end < 0 {
				end = len(rest)
			}
			raw := rest[:end]
			p.at += end
			switch {
			case len(stack) > 0:
				parent := stack[len(stack)-1]
				parent.children = append(parent.children, content{text: unescape(raw)})
			case strings.TrimSpace(raw) == "":
			default:
				return nil, p.error("text outside the <screen>")
			}
		}
	}
	if len(stack) > 0 {
		open := stack[len(stack)-1]
		return nil, markupError(open.line, "<%s> isn't closed", open.name)
	}
	if rest := strings.TrimSpace(markup[p.at:]); rest != "" && !strings.HasPrefix(rest, "<!--") {
		return nil, p.error("something after the <screen>")
	}
	if root == nil {
		return nil, markupError(1, "there's no <screen>")
	}
	return root, nil
}

type parser struct {
	source string
	at     int
	// counted is how far lines have been counted, and lines how many there were before it.
	counted, lines int
}

// line is the line the parser's at, from 1.
func (p *parser) line() int {
	p.lines += strings.Count(p.source[p.counted:p.at], "\n")
	p.counted = p.at
	return p.lines + 1
}

func (p *parser) error(format string, args ...any) *MarkupError {
	return markupError(p.line(), format, args...)
}

func (p *parser) skipSpace() {
	rest := p.source[p.at:]
	p.at += len(rest) - len(strings.TrimLeftFunc(rest, unicode.IsSpace))
}

func (p *parser) expect(wanted byte) error {
	if strings.HasPrefix(p.source[p.at:], string(wanted)) {
		p.at++
		return nil
	}
	return p.error("expected `%c`", wanted)
}

// name is the name of an element or an attribute, as menu-item or full-width.
func (p *parser) name() (string, error) {
	rest := p.source[p.at:]
	end := strings.IndexFunc(rest, func(r rune) bool {
		return !(r < utf8.RuneSelf && (r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || r >= '0' && r <= '9') ||
			r == '-' || r == '_' || r == ':')
	})
	if end < 0 {
		end = len(rest)
	}
	if end == 0 {
		next := ' '
		if rest != "" {
			next, _ = utf8.DecodeRuneInString(rest)
		}
		return "", p.error("expected a name, not %s", quoteChar(next))
	}
	p.at += end
	return rest[:end], nil
}

// quoted is an attribute's value, in double or single quotes.
func (p *parser) quoted() (string, error) {
	rest := p.source[p.at:]
	if rest == "" || rest[0] != '"' && rest[0] != '\'' {
		return "", p.error("an attribute's value goes in quotes")
	}
	end := strings.IndexByte(rest[1:], rest[0])
	if end < 0 {
		return "", p.error("an attribute's value that doesn't end")
	}
	value := unescape(rest[1 : end+1])
	p.at += end + 2
	return value, nil
}

// quoteChar is a character in single quotes, escaped as Rust's {:?} escapes it.
func quoteChar(r rune) string {
	switch r {
	case 0:
		return `'\0'`
	case '\t':
		return `'\t'`
	case '\r':
		return `'\r'`
	case '\n':
		return `'\n'`
	case '\'':
		return `'\''`
	case '\\':
		return `'\\'`
	}
	if !unicode.IsPrint(r) || unicode.In(r, unicode.Mn, unicode.Me) {
		return fmt.Sprintf(`'\u{%x}'`, r)
	}
	return "'" + string(r) + "'"
}

// unescape is text with its entities read back, as a template escapes what it's given. An & that
// isn't one is itself, as HTML has it.
func unescape(text string) string {
	if !strings.Contains(text, "&") {
		return text
	}
	var out strings.Builder
	out.Grow(len(text))
	rest := text
	for {
		start := strings.IndexByte(rest, '&')
		if start < 0 {
			break
		}
		out.WriteString(rest[:start])
		rest = rest[start:]
		if name, character, ok := entity(rest); ok {
			out.WriteRune(character)
			rest = rest[len(name)+2:]
		} else {
			out.WriteByte('&')
			rest = rest[1:]
		}
	}
	out.WriteString(rest)
	return out.String()
}

// entity is the entity rest starts with, such as &amp;: its name, and the character it stands for.
func entity(rest string) (string, rune, bool) {
	end := strings.IndexByte(rest[1:], ';')
	if end < 0 || end > 10 {
		return "", 0, false
	}
	name := rest[1 : end+1]
	switch name {
	case "amp":
		return name, '&', true
	case "lt":
		return name, '<', true
	case "gt":
		return name, '>', true
	case "quot":
		return name, '"', true
	case "apos":
		return name, '\'', true
	case "nbsp":
		return name, ' ', true
	}
	number, ok := strings.CutPrefix(name, "#")
	if !ok {
		return "", 0, false
	}
	base := 10
	if hex, ok := strings.CutPrefix(number, "x"); ok {
		number, base = hex, 16
	} else if hex, ok := strings.CutPrefix(number, "X"); ok {
		number, base = hex, 16
	}
	code, err := strconv.ParseUint(withoutPlus(number), base, 32)
	if err != nil || !utf8.ValidRune(rune(code)) {
		return "", 0, false
	}
	return name, rune(code), true
}
