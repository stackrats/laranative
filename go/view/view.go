// Package view builds native screens: a route answers with a [Screen] instead of a page, and the
// phone draws it with its own toolkit, Jetpack Compose on Android and SwiftUI on iOS, with no
// webview. The JSON is the same as Laravel Rust's `laranative::view`, so the phone draws either.
//
//	route.Get("/places", func(r *web.Request) *web.Response {
//		return view.NewScreen("Places").
//			Action("add", "Drop a waypoint", view.Submit("/waypoints")).
//			Refreshable().
//			Child(view.Text("Where you've been.").Muted()).
//			Child(view.Section(
//				view.Item("The waterfall").Subtitle("1.2 km north").On(view.Visit("/waypoints/1")),
//				view.Item("The lookout").Subtitle("3 km east").On(view.Visit("/waypoints/2")),
//			).Title("Nearby")).
//			Response()
//	})
//
// Taps are requests: a tap's [Action] goes to the app's routes, as a link or a form would. [Visit]
// a screen and it slides in; [Submit] a screen's fields and their values go as JSON, and the
// redirect that follows shows where it leads. Cookies are the app's, as for its pages.
package view

import (
	"encoding/json"
	"strings"

	"go.laravel.com/web"
)

const (
	// ContentType is the content type of a screen's JSON.
	ContentType = "application/vnd.laranative.screen+json"
	// ScreenRequestHeader is the header the bridge sends with the requests native screens make.
	ScreenRequestHeader = "x-laranative-screen"
	// ActionEvent is the native event a tap sends, which the bridge turns into a request. Apps
	// don't listen for it.
	ActionEvent = `LaraNative\View\Action`
)

// Tone is the colours a component takes.
type Tone string

const (
	Default Tone = ""
	Muted   Tone = "muted"
	Accent  Tone = "accent"
	Danger  Tone = "danger"
	Success Tone = "success"
	Warning Tone = "warning"
)

// Node is a part of a screen: text, an image, a list item, a button, a field, or a layout holding
// more.
type Node interface {
	fields() map[string]any
}

func tagged(kind string, fields map[string]any) map[string]any {
	fields["type"] = kind
	return fields
}

func list(children []Node) []any {
	out := make([]any, 0, len(children))
	for _, child := range children {
		out = append(out, child.fields())
	}
	return out
}

func set[T any](fields map[string]any, key string, value *T) {
	if value != nil {
		fields[key] = *value
	}
}

func flag(fields map[string]any, key string, on bool) {
	if on {
		fields[key] = true
	}
}

func tone(fields map[string]any, t Tone) {
	if t != Default {
		fields["tone"] = string(t)
	}
}

func ptr[T any](value T) *T { return &value }

func clip[T any](items []T) []T { return items[:len(items):len(items)] }

// Action is what a tap does.
type Action struct {
	kind                           string
	url, method                    *string
	replace, push, refreshParent   bool
	sheet, tab                     bool
	prompt                         *Question
	confirmTitle, confirmMessage   *string
	confirmButton                  string
	confirmDestructive, confirming bool
}

func (a Action) fields() map[string]any {
	fields := map[string]any{"type": a.kind}
	set(fields, "url", a.url)
	set(fields, "method", a.method)
	flag(fields, "replace", a.replace)
	flag(fields, "push", a.push)
	flag(fields, "refresh_parent", a.refreshParent)
	flag(fields, "sheet", a.sheet)
	flag(fields, "tab", a.tab)
	if a.confirming {
		confirm := map[string]any{"title": *a.confirmTitle}
		if a.confirmButton != "" {
			confirm["button"] = a.confirmButton
		}
		set(confirm, "message", a.confirmMessage)
		flag(confirm, "destructive", a.confirmDestructive)
		fields["confirm"] = confirm
	}
	if a.prompt != nil {
		fields["prompt"] = a.prompt.fields()
	}
	return fields
}

// Question is a question to answer in words before an action goes ahead, which [Prompt] makes.
type Question struct {
	title, name, button         string
	message, placeholder, value *string
}

// Prompt is an alert asking title, with a field for the answer, which a submit sends as name.
func Prompt(title, name string) Question { return Question{title: title, name: name} }

// Message is more about what's asked.
func (p Question) Message(message string) Question { p.message = &message; return p }

// Placeholder is what the field says while it's empty.
func (p Question) Placeholder(placeholder string) Question { p.placeholder = &placeholder; return p }

// Value is what's in the field as it's asked.
func (p Question) Value(value string) Question {
	p.value = nil
	if value != "" {
		p.value = &value
	}
	return p
}

// Button is the button that goes ahead: the phone's "OK", in its language, unless it says.
func (p Question) Button(button string) Question { p.button = button; return p }

func (p Question) fields() map[string]any {
	fields := map[string]any{"title": p.title, "name": p.name}
	if p.button != "" {
		fields["button"] = p.button
	}
	set(fields, "message", p.message)
	set(fields, "placeholder", p.placeholder)
	set(fields, "value", p.value)
	return fields
}

// Prompt asks for some words first, in an alert with a field, which a submit sends with the
// screen's values.
func (a Action) Prompt(question Question) Action { a.prompt = &question; return a }

// Visit opens url: a screen slides in, a page opens in the webview.
func Visit(url string) Action { return Action{kind: "visit", url: &url} }

// Submit sends the screen's fields to url as JSON, with POST unless [Action.Method] says otherwise.
func Submit(url string) Action { return Action{kind: "submit", url: &url} }

// Back goes back a screen.
func Back() Action { return Action{kind: "back"} }

// Reload asks for the screen again.
func Reload() Action { return Action{kind: "reload"} }

// Open opens url in the phone's browser.
func Open(url string) Action { return Action{kind: "open", url: &url} }

// Method is the HTTP method a submit uses, such as "PUT" or "DELETE".
func (a Action) Method(method string) Action { a.method = ptr(strings.ToUpper(method)); return a }

// Replace shows what it leads to in place of this screen.
func (a Action) Replace() Action { a.replace, a.push = true, false; return a }

// Push shows what it leads to over this screen, even when it redirects back.
func (a Action) Push() Action { a.push, a.replace = true, false; return a }

// RefreshParent reloads the screen under this one once it's done, such as a list after a delete.
func (a Action) RefreshParent() Action { a.refreshParent = true; return a }

// Sheet opens the screen it leads to in a sheet over this one, such as a form to fill in. Screens
// it leads to open in the sheet too; a form whose redirect leads to a screen under it closes it.
func (a Action) Sheet() Action { a.sheet, a.tab = true, false; return a }

// Tab goes to the tab of the screen's tab bar whose first screen is at the URL, as tapping it does.
func (a Action) Tab() Action { a.tab, a.sheet = true, false; return a }

// Confirm asks first, with a title and the button that goes ahead.
func (a Action) Confirm(title, button string) Action {
	a.confirming, a.confirmTitle, a.confirmMessage, a.confirmButton, a.confirmDestructive = true, &title, nil, button, false
	return a
}

// ConfirmDestructive asks first, for something that can't be undone.
func (a Action) ConfirmDestructive(title, message, button string) Action {
	a.confirming, a.confirmTitle, a.confirmMessage, a.confirmButton, a.confirmDestructive = true, &title, &message, button, true
	return a
}

type toolbarButton struct {
	icon, label string
	on          Action
}

func (b toolbarButton) fields() map[string]any {
	return map[string]any{"icon": b.icon, "label": b.label, "on": b.on.fields()}
}

// SearchField is a screen's search field, which [Search] makes.
type SearchField struct {
	name               string
	placeholder, value *string
}

// Search is a search field whose text the screen gets in its query string as name, such as "q".
func Search(name string) SearchField { return SearchField{name: name} }

// Placeholder is what it says while it's empty.
func (f SearchField) Placeholder(placeholder string) SearchField {
	f.placeholder = &placeholder
	return f
}

// Value is what's in it as the screen opens: what was searched for.
func (f SearchField) Value(value string) SearchField {
	f.value = nil
	if value != "" {
		f.value = &value
	}
	return f
}

func (f SearchField) fields() map[string]any {
	fields := map[string]any{"name": f.name}
	set(fields, "placeholder", f.placeholder)
	set(fields, "value", f.value)
	return fields
}

// TabBarItem is one of a [Screen.TabBar]'s tabs, which [TabItem] makes.
type TabBarItem struct {
	icon, label, url string
	badge            *string
	selected         bool
}

// TabItem is a tab of a tab bar: its icon, its label, and the URL of its first screen.
func TabItem(icon, label, url string) TabBarItem {
	return TabBarItem{icon: icon, label: label, url: url}
}

// Badge puts a badge on its icon, such as how many are new. An empty one shows nothing.
func (t TabBarItem) Badge(badge string) TabBarItem {
	t.badge = nil
	if badge != "" {
		t.badge = &badge
	}
	return t
}

// Selected makes it the tab this screen is part of, where its path doesn't say.
func (t TabBarItem) Selected() TabBarItem { t.selected = true; return t }

func (t TabBarItem) fields() map[string]any {
	fields := map[string]any{"icon": t.icon, "label": t.label, "url": t.url}
	set(fields, "badge", t.badge)
	flag(fields, "selected", t.selected)
	return fields
}

// Screen is a native screen: a title, buttons in its top bar, and a scrolling body. Return
// [Screen.Response] from a route, as a page would be.
type Screen struct {
	title                    string
	actions                  []toolbarButton
	body                     []Node
	refreshable              bool
	floating                 *toolbarButton
	scheme, accent, backdrop *string
	reloadOn                 []string
	message                  *string
	tabBar                   []TabBarItem
	search                   *SearchField
	messageAction            *toolbarButton
}

// NewScreen is a screen with a title.
func NewScreen(title string) Screen { return Screen{title: title} }

// Child adds node to the body.
func (s Screen) Child(node Node) Screen { s.body = append(clip(s.body), node); return s }

// Children adds nodes to the body.
func (s Screen) Children(nodes ...Node) Screen { s.body = append(clip(s.body), nodes...); return s }

// Action adds a button to the top bar.
func (s Screen) Action(icon, label string, on Action) Screen {
	s.actions = append(clip(s.actions), toolbarButton{icon, label, on})
	return s
}

// Floating adds the floating button, as for adding something.
func (s Screen) Floating(icon, label string, on Action) Screen {
	s.floating = &toolbarButton{icon, label, on}
	return s
}

// TabBar is the app's tab bar, along the bottom: its main parts, each a tab with screens of its own.
// It shows on the screens that have it.
func (s Screen) TabBar(tabs ...TabBarItem) Screen {
	s.tabBar = append([]TabBarItem{}, tabs...)
	return s
}

// Search puts a search field at the top: as the owner types, the screen loads again with what they
// typed in its query string.
func (s Screen) Search(field SearchField) Screen { s.search = &field; return s }

// Refreshable lets the owner pull down to reload.
func (s Screen) Refreshable() Screen { s.refreshable = true; return s }

// ReloadOn reloads the screen when the native event named event comes, such as a photo taken.
func (s Screen) ReloadOn(event string) Screen { s.reloadOn = append(clip(s.reloadOn), event); return s }

// Message shows message briefly as the screen opens, such as "Saved". An empty one shows nothing.
func (s Screen) Message(message string) Screen {
	s.message = nil
	if message != "" {
		s.message = &message
	}
	return s
}

// MessageAction puts a button on the screen's message, such as Undo after a delete.
func (s Screen) MessageAction(label string, on Action) Screen {
	s.messageAction = &toolbarButton{label: label, on: on}
	return s
}

// Dark draws the screen dark, whatever the phone's setting.
func (s Screen) Dark() Screen { s.scheme = ptr("dark"); return s }

// Light draws the screen light, whatever the phone's setting.
func (s Screen) Light() Screen { s.scheme = ptr("light"); return s }

// Accent is the screen's accent colour, such as "#f53003".
func (s Screen) Accent(color string) Screen { s.accent = &color; return s }

// Background is the screen's background colour.
func (s Screen) Background(color string) Screen { s.backdrop = &color; return s }

// JSON is the screen as the phone receives it.
func (s Screen) JSON() map[string]any {
	fields := map[string]any{"title": s.title, "body": list(s.body), "laranative": "screen"}
	if len(s.actions) > 0 {
		actions := make([]any, 0, len(s.actions))
		for _, action := range s.actions {
			actions = append(actions, action.fields())
		}
		fields["actions"] = actions
	}
	flag(fields, "refreshable", s.refreshable)
	if s.floating != nil {
		fields["floating"] = s.floating.fields()
	}
	set(fields, "scheme", s.scheme)
	set(fields, "accent", s.accent)
	set(fields, "background", s.backdrop)
	if len(s.reloadOn) > 0 {
		fields["reload_on"] = append([]string{}, s.reloadOn...)
	}
	set(fields, "message", s.message)
	if len(s.tabBar) > 0 {
		tabs := make([]any, 0, len(s.tabBar))
		for _, tab := range s.tabBar {
			tabs = append(tabs, tab.fields())
		}
		fields["tab_bar"] = tabs
	}
	if s.search != nil {
		fields["search"] = s.search.fields()
	}
	if s.messageAction != nil {
		fields["message_action"] = map[string]any{"label": s.messageAction.label, "on": s.messageAction.on.fields()}
	}
	return fields
}

// MarshalJSON writes [Screen.JSON].
func (s Screen) MarshalJSON() ([]byte, error) { return json.Marshal(s.JSON()) }

// Response is the screen as a route's answer.
func (s Screen) Response() *web.Response {
	return web.JSON(s.JSON()).WithHeader("Content-Type", ContentType).WithHeader("Cache-Control", "no-store")
}

// TextNode is text.
type TextNode struct {
	text         string
	style, align *string
	tone         Tone
	bold         bool
	lines        *int
	animate      bool
	markdown     bool
}

// Text is text, in the body's style.
func Text(text string) TextNode { return TextNode{text: text} }

func (t TextNode) fields() map[string]any {
	fields := map[string]any{"text": t.text}
	set(fields, "style", t.style)
	tone(fields, t.tone)
	set(fields, "align", t.align)
	flag(fields, "bold", t.bold)
	set(fields, "lines", t.lines)
	flag(fields, "animate", t.animate)
	flag(fields, "markdown", t.markdown)
	return tagged("text", fields)
}

// Markdown reads its text as Markdown within a line: **bold**, *italic*, `code`, and [links](/terms),
// which open the app's screens or, for a website's, the browser.
func (t TextNode) Markdown() TextNode { t.markdown = true; return t }

func (t TextNode) Title() TextNode          { t.style = ptr("title"); return t }
func (t TextNode) Headline() TextNode       { t.style = ptr("headline"); return t }
func (t TextNode) Caption() TextNode        { t.style = ptr("caption"); return t }
func (t TextNode) Tone(tone Tone) TextNode  { t.tone = tone; return t }
func (t TextNode) Muted() TextNode          { return t.Tone(Muted) }
func (t TextNode) Center() TextNode         { t.align = ptr("center"); return t }
func (t TextNode) Bold() TextNode           { t.bold = true; return t }
func (t TextNode) Lines(lines int) TextNode { t.lines = &lines; return t }

// Animated animates a change of the text when the screen loads again: a number counts to its new
// value. Keyed names it, so the phone knows it's the same text.
func (t TextNode) Animated() TextNode { t.animate = true; return t }

// ImageNode is an image: from the app's own routes, sent with the screen, or from the network.
type ImageNode struct {
	src                    string
	height, aspect, corner *float64
	fit, alt               *string
	circle                 bool
	on                     *Action
}

// Image is the image at src.
func Image(src string) ImageNode { return ImageNode{src: src} }

func (i ImageNode) fields() map[string]any {
	fields := map[string]any{"src": i.src}
	set(fields, "height", i.height)
	set(fields, "aspect", i.aspect)
	set(fields, "fit", i.fit)
	set(fields, "corner", i.corner)
	flag(fields, "circle", i.circle)
	set(fields, "alt", i.alt)
	if i.on != nil {
		fields["on"] = i.on.fields()
	}
	return tagged("image", fields)
}

// On is what tapping it does, such as opening the photo. Give it an [ImageNode.Alt] too.
func (i ImageNode) On(action Action) ImageNode { i.on = &action; return i }

func (i ImageNode) Height(height float64) ImageNode { i.height = &height; return i }
func (i ImageNode) Aspect(aspect float64) ImageNode { i.aspect = &aspect; return i }
func (i ImageNode) Contain() ImageNode              { i.fit = ptr("contain"); return i }
func (i ImageNode) Corner(radius float64) ImageNode { i.corner = &radius; return i }
func (i ImageNode) Circle() ImageNode               { i.circle = true; return i }
func (i ImageNode) Alt(alt string) ImageNode        { i.alt = &alt; return i }

// IconNode is an icon, by its Material Symbols name, which iOS maps to SF Symbols.
type IconNode struct {
	name  string
	size  *float64
	tone  Tone
	label *string
}

// Icon is the icon named name.
func Icon(name string) IconNode { return IconNode{name: name} }

func (i IconNode) fields() map[string]any {
	fields := map[string]any{"name": i.name}
	set(fields, "size", i.size)
	tone(fields, i.tone)
	set(fields, "label", i.label)
	return tagged("icon", fields)
}

func (i IconNode) Label(label string) IconNode { i.label = &label; return i }
func (i IconNode) Size(size float64) IconNode  { i.size = &size; return i }
func (i IconNode) Tone(tone Tone) IconNode     { i.tone = tone; return i }

// RowNode lays its children out side by side.
type RowNode struct {
	children []Node
	spacing  *float64
	align    *string
}

// Row is children side by side.
func Row(children ...Node) RowNode { return RowNode{children: children} }

func (r RowNode) fields() map[string]any {
	fields := map[string]any{"children": list(r.children)}
	set(fields, "spacing", r.spacing)
	set(fields, "align", r.align)
	return tagged("row", fields)
}

func (r RowNode) Spacing(spacing float64) RowNode { r.spacing = &spacing; return r }
func (r RowNode) Top() RowNode                    { r.align = ptr("top"); return r }

// ColumnNode lays its children out one under another.
type ColumnNode struct {
	children         []Node
	spacing, padding *float64
	align            *string
}

// Column is children one under another.
func Column(children ...Node) ColumnNode { return ColumnNode{children: children} }

func (c ColumnNode) fields() map[string]any {
	fields := map[string]any{"children": list(c.children)}
	set(fields, "spacing", c.spacing)
	set(fields, "align", c.align)
	set(fields, "padding", c.padding)
	return tagged("column", fields)
}

func (c ColumnNode) Spacing(spacing float64) ColumnNode { c.spacing = &spacing; return c }
func (c ColumnNode) Center() ColumnNode                 { c.align = ptr("center"); return c }
func (c ColumnNode) Padding(padding float64) ColumnNode { c.padding = &padding; return c }

// CardNode is its children on a card, which a tap may act on.
type CardNode struct {
	children []Node
	on       *Action
}

// Card is children on a card.
func Card(children ...Node) CardNode { return CardNode{children: children} }

func (c CardNode) fields() map[string]any {
	fields := map[string]any{"children": list(c.children)}
	if c.on != nil {
		fields["on"] = c.on.fields()
	}
	return tagged("card", fields)
}

func (c CardNode) On(action Action) CardNode { c.on = &action; return c }

// SectionNode is a grouped list, with a title and a footer.
type SectionNode struct {
	children            []Node
	title, footer, more *string
}

// Section is children as a grouped list, usually items.
func Section(children ...Node) SectionNode { return SectionNode{children: children} }

func (s SectionNode) fields() map[string]any {
	fields := map[string]any{"children": list(s.children)}
	set(fields, "title", s.title)
	set(fields, "footer", s.footer)
	set(fields, "more", s.more)
	return tagged("section", fields)
}

// More is where its next rows are, such as a paginator's next page: the phone loads it as the
// owner scrolls to its end, and adds its rows. An empty one, as on the last page, is none.
func (s SectionNode) More(url string) SectionNode {
	s.more = nil
	if url != "" {
		s.more = &url
	}
	return s
}

// MapNode is a map with pins on it: MapKit on iOS, MapLibre on Android (the maps plugin).
type MapNode struct {
	latitude, longitude, zoom *float64
	height                    *float64
	pins                      []PinMarker
}

// Map is a map, showing its pins: [MapNode.Center] says where, otherwise.
func Map() MapNode { return MapNode{} }

// Center centres it here, rather than on its pins.
func (m MapNode) Center(latitude, longitude float64) MapNode {
	m.latitude, m.longitude = &latitude, &longitude
	return m
}

// Zoom is how close, from 0 (the world) to 20 (a building).
func (m MapNode) Zoom(zoom float64) MapNode { m.zoom = &zoom; return m }

// Height is how tall it is: 240 unless it says.
func (m MapNode) Height(height float64) MapNode { m.height = &height; return m }

// Pin adds pins to it.
func (m MapNode) Pin(pins ...PinMarker) MapNode { m.pins = append(clip(m.pins), pins...); return m }

func (m MapNode) fields() map[string]any {
	fields := map[string]any{}
	set(fields, "latitude", m.latitude)
	set(fields, "longitude", m.longitude)
	set(fields, "zoom", m.zoom)
	set(fields, "height", m.height)
	if len(m.pins) > 0 {
		pins := make([]any, 0, len(m.pins))
		for _, pin := range m.pins {
			pins = append(pins, pin.fields())
		}
		fields["pins"] = pins
	}
	return tagged("map", fields)
}

// PinMarker is a pin on a map, which [Pin] makes.
type PinMarker struct {
	latitude, longitude float64
	title, subtitle     *string
	on                  *Action
}

// Pin is a pin at latitude, longitude.
func Pin(latitude, longitude float64) PinMarker {
	return PinMarker{latitude: latitude, longitude: longitude}
}

// Title is what it's called, which shows as it's tapped.
func (p PinMarker) Title(title string) PinMarker { p.title = &title; return p }

// Subtitle is more about it.
func (p PinMarker) Subtitle(subtitle string) PinMarker { p.subtitle = &subtitle; return p }

// On is what tapping its title does.
func (p PinMarker) On(action Action) PinMarker { p.on = &action; return p }

func (p PinMarker) fields() map[string]any {
	fields := map[string]any{"latitude": p.latitude, "longitude": p.longitude}
	set(fields, "title", p.title)
	set(fields, "subtitle", p.subtitle)
	if p.on != nil {
		fields["on"] = p.on.fields()
	}
	return fields
}

// VideoNode is a video, with the phone's own player: ExoPlayer on Android (the video plugin), AVKit
// on iOS.
type VideoNode struct {
	src                    string
	aspect                 *float64
	autoplay, muted, loops bool
}

// Video is the video at src: a website's, or a file on the phone.
func Video(src string) VideoNode { return VideoNode{src: src} }

// Aspect is its width over its height: 16/9 unless it says.
func (v VideoNode) Aspect(aspect float64) VideoNode { v.aspect = &aspect; return v }

// Autoplay plays it as the screen shows.
func (v VideoNode) Autoplay() VideoNode { v.autoplay = true; return v }

// Muted plays it with no sound, until it's turned up.
func (v VideoNode) Muted() VideoNode { v.muted = true; return v }

// Loops plays it again from the start when it ends.
func (v VideoNode) Loops() VideoNode { v.loops = true; return v }

func (v VideoNode) fields() map[string]any {
	fields := map[string]any{"src": v.src}
	set(fields, "aspect", v.aspect)
	flag(fields, "autoplay", v.autoplay)
	flag(fields, "muted", v.muted)
	flag(fields, "loop", v.loops)
	return tagged("video", fields)
}

// GridNode lays its children out in a grid, a row at a time.
type GridNode struct {
	children []Node
	columns  int
	spacing  *float64
}

// Grid is children in a grid, two across unless [GridNode.Columns] says.
func Grid(children ...Node) GridNode { return GridNode{children: children, columns: 2} }

func (g GridNode) fields() map[string]any {
	fields := map[string]any{"children": list(g.children), "columns": g.columns}
	set(fields, "spacing", g.spacing)
	return tagged("grid", fields)
}

// Columns is how many across, at least one.
func (g GridNode) Columns(columns int) GridNode { g.columns = max(columns, 1); return g }

// Spacing is the space between them, across and down.
func (g GridNode) Spacing(spacing float64) GridNode { g.spacing = &spacing; return g }

func (s SectionNode) Title(title string) SectionNode   { s.title = &title; return s }
func (s SectionNode) Footer(footer string) SectionNode { s.footer = &footer; return s }

// ItemNode is a list item: a title, a subtitle and detail, an icon or image before it.
type ItemNode struct {
	title            string
	subtitle, detail *string
	leading          Node
	chevron          *bool
	tone             Tone
	on               *Action
	menu, swipe      []MenuEntry
}

// Item is a list item with a title.
func Item(title string) ItemNode { return ItemNode{title: title} }

func (i ItemNode) fields() map[string]any {
	fields := map[string]any{"title": i.title}
	set(fields, "subtitle", i.subtitle)
	set(fields, "detail", i.detail)
	if i.leading != nil {
		fields["leading"] = i.leading.fields()
	}
	set(fields, "chevron", i.chevron)
	tone(fields, i.tone)
	if i.on != nil {
		fields["on"] = i.on.fields()
	}
	if len(i.menu) > 0 {
		fields["menu"] = entries(i.menu)
	}
	if len(i.swipe) > 0 {
		fields["swipe"] = entries(i.swipe)
	}
	return tagged("item", fields)
}

func (i ItemNode) Subtitle(subtitle string) ItemNode { i.subtitle = &subtitle; return i }
func (i ItemNode) Detail(detail string) ItemNode     { i.detail = &detail; return i }
func (i ItemNode) Icon(name string) ItemNode         { i.leading = Icon(name); return i }
func (i ItemNode) Image(image ImageNode) ItemNode    { i.leading = image; return i }
func (i ItemNode) Chevron(chevron bool) ItemNode     { i.chevron = &chevron; return i }
func (i ItemNode) Danger() ItemNode                  { i.tone = Danger; return i }
func (i ItemNode) On(action Action) ItemNode         { i.on = &action; return i }

// Menu offers actions on pressing and holding the row.
func (i ItemNode) Menu(items ...MenuEntry) ItemNode { i.menu = items; return i }

// Swipe reveals actions on swiping the row from right to left; a full swipe runs the first.
func (i ItemNode) Swipe(items ...MenuEntry) ItemNode { i.swipe = items; return i }

// ButtonNode is a button.
type ButtonNode struct {
	label       string
	on          Action
	icon, style *string
	tone        Tone
	full        bool
}

// Button is a button that does on.
func Button(label string, on Action) ButtonNode { return ButtonNode{label: label, on: on} }

func (b ButtonNode) fields() map[string]any {
	fields := map[string]any{"label": b.label, "on": b.on.fields()}
	set(fields, "icon", b.icon)
	set(fields, "style", b.style)
	tone(fields, b.tone)
	flag(fields, "full", b.full)
	return tagged("button", fields)
}

func (b ButtonNode) Icon(name string) ButtonNode { b.icon = &name; return b }
func (b ButtonNode) Tonal() ButtonNode           { b.style = ptr("tonal"); return b }
func (b ButtonNode) Outlined() ButtonNode        { b.style = ptr("outlined"); return b }
func (b ButtonNode) Plain() ButtonNode           { b.style = ptr("text"); return b }
func (b ButtonNode) Danger() ButtonNode          { b.tone = Danger; return b }
func (b ButtonNode) FullWidth() ButtonNode       { b.full = true; return b }

// FieldNode is a text field, which a submit sends under its name.
type FieldNode struct {
	name                                  string
	label, value, placeholder, input, err *string
}

// Field is a text field named name.
func Field(name string) FieldNode { return FieldNode{name: name} }

func (f FieldNode) fields() map[string]any {
	fields := map[string]any{"name": f.name}
	set(fields, "label", f.label)
	set(fields, "value", f.value)
	set(fields, "placeholder", f.placeholder)
	set(fields, "input", f.input)
	set(fields, "error", f.err)
	return tagged("field", fields)
}

func (f FieldNode) Label(label string) FieldNode             { f.label = &label; return f }
func (f FieldNode) Value(value string) FieldNode             { f.value = &value; return f }
func (f FieldNode) Placeholder(placeholder string) FieldNode { f.placeholder = &placeholder; return f }
func (f FieldNode) Email() FieldNode                         { f.input = ptr("email"); return f }
func (f FieldNode) Number() FieldNode                        { f.input = ptr("number"); return f }
func (f FieldNode) Password() FieldNode                      { f.input = ptr("password"); return f }

// Secret is a field for a secret the phone's password manager shouldn't offer to keep.
func (f FieldNode) Secret() FieldNode    { f.input = ptr("secret"); return f }
func (f FieldNode) Multiline() FieldNode { f.input = ptr("multiline"); return f }

// URL is a field for a web address or link: its keyboard, and no capitals or corrections.
func (f FieldNode) URL() FieldNode { f.input = ptr("url"); return f }

// Phone is a field for a phone number, with the dial pad.
func (f FieldNode) Phone() FieldNode               { f.input = ptr("phone"); return f }
func (f FieldNode) Error(message string) FieldNode { f.err = &message; return f }

// RichTextNode is rich text the person writes and formats, with a toolbar: bold, italic,
// underline and strikethrough, headings and lists. Its value is a delta, Quill's format, which a
// submit sends under its name. With Save, it saves by itself as they type, a moment after they
// stop, and keeps what's been typed since it last saved when the screen loads again.
type RichTextNode struct {
	name             string
	value            any
	placeholder, err *string
	save             *Action
}

// RichText is rich text, named for a submit.
func RichText(name string) RichTextNode { return RichTextNode{name: name} }

func (r RichTextNode) fields() map[string]any {
	fields := map[string]any{"name": r.name}
	if r.value != nil {
		fields["value"] = r.value
	}
	set(fields, "placeholder", r.placeholder)
	if r.save != nil {
		fields["save"] = r.save.fields()
	}
	set(fields, "error", r.err)
	return tagged("richtext", fields)
}

// Value is what it says, as a delta.
func (r RichTextNode) Value(delta any) RichTextNode { r.value = delta; return r }

// Placeholder is what it says while it's empty.
func (r RichTextNode) Placeholder(text string) RichTextNode { r.placeholder = &text; return r }

// Save saves it by itself as the person types: action, a Submit, sends the screen's values.
func (r RichTextNode) Save(action Action) RichTextNode { r.save = &action; return r }

// Error is what's wrong with its value.
func (r RichTextNode) Error(message string) RichTextNode { r.err = &message; return r }

// ToggleNode is a switch, which a submit sends under its name.
type ToggleNode struct {
	name, label string
	value       bool
	subtitle    *string
	on          *Action
}

// Toggle is a switch named name, on or off.
func Toggle(name, label string, value bool) ToggleNode {
	return ToggleNode{name: name, label: label, value: value}
}

func (t ToggleNode) fields() map[string]any {
	fields := map[string]any{"name": t.name, "label": t.label, "value": t.value}
	set(fields, "subtitle", t.subtitle)
	if t.on != nil {
		fields["on"] = t.on.fields()
	}
	return tagged("toggle", fields)
}

func (t ToggleNode) Subtitle(subtitle string) ToggleNode { t.subtitle = &subtitle; return t }

// On acts when the switch is flipped, such as submitting it straight away.
func (t ToggleNode) On(action Action) ToggleNode { t.on = &action; return t }

// SpacerNode is space.
type SpacerNode struct{ size *float64 }

// Spacer is space, as much as there is unless [SpacerNode.Size] says.
func Spacer() SpacerNode { return SpacerNode{} }

func (s SpacerNode) fields() map[string]any {
	fields := map[string]any{}
	set(fields, "size", s.size)
	return tagged("spacer", fields)
}

func (s SpacerNode) Size(size float64) SpacerNode { s.size = &size; return s }

// DividerNode is a line between parts.
type DividerNode struct{}

// Divider is a line between parts.
func Divider() DividerNode { return DividerNode{} }

func (DividerNode) fields() map[string]any { return tagged("divider", map[string]any{}) }

// BadgeNode is a small label, in the accent colour unless toned.
type BadgeNode struct {
	text string
	tone Tone
}

// Badge is a small label.
func Badge(text string) BadgeNode { return BadgeNode{text: text, tone: Accent} }

func (b BadgeNode) fields() map[string]any {
	fields := map[string]any{"text": b.text}
	tone(fields, b.tone)
	return tagged("badge", fields)
}

func (b BadgeNode) Tone(tone Tone) BadgeNode { b.tone = tone; return b }

// ClockNode is a clock the phone keeps ticking, second by second, with nothing sent from the
// app: the time left until a moment, or the time since one, as `12:04` or `1:02:03`.
type ClockNode struct {
	until, since *int64
	done         *string
	style, align *string
	tone         Tone
	bold         bool
}

// Countdown is the time left until until, in seconds since 1970, counting down to `0:00`.
func Countdown(until int64) ClockNode { return ClockNode{until: &until} }

// Stopwatch is the time since since, in seconds since 1970, counting up.
func Stopwatch(since int64) ClockNode { return ClockNode{since: &since} }

func (c ClockNode) fields() map[string]any {
	fields := map[string]any{}
	set(fields, "until", c.until)
	set(fields, "since", c.since)
	set(fields, "done", c.done)
	set(fields, "style", c.style)
	tone(fields, c.tone)
	set(fields, "align", c.align)
	flag(fields, "bold", c.bold)
	return tagged("clock", fields)
}

// Done is what a countdown says once it reaches zero, such as "Time's up", rather than `0:00`.
func (c ClockNode) Done(text string) ClockNode { c.done = &text; return c }
func (c ClockNode) Title() ClockNode           { c.style = ptr("title"); return c }
func (c ClockNode) Headline() ClockNode        { c.style = ptr("headline"); return c }
func (c ClockNode) Caption() ClockNode         { c.style = ptr("caption"); return c }
func (c ClockNode) Tone(tone Tone) ClockNode   { c.tone = tone; return c }
func (c ClockNode) Muted() ClockNode           { return c.Tone(Muted) }
func (c ClockNode) Center() ClockNode          { c.align = ptr("center"); return c }
func (c ClockNode) Bold() ClockNode            { c.bold = true; return c }

// EmptyNode is what a list shows with nothing in it.
type EmptyNode struct {
	title         string
	icon, message *string
	button        *ButtonNode
}

// Empty is an empty list's title.
func Empty(title string) EmptyNode { return EmptyNode{title: title} }

func (e EmptyNode) fields() map[string]any {
	fields := map[string]any{"title": e.title}
	set(fields, "icon", e.icon)
	set(fields, "message", e.message)
	if e.button != nil {
		fields["button"] = e.button.fields()
	}
	return tagged("empty", fields)
}

func (e EmptyNode) Icon(name string) EmptyNode         { e.icon = &name; return e }
func (e EmptyNode) Message(message string) EmptyNode   { e.message = &message; return e }
func (e EmptyNode) Button(button ButtonNode) EmptyNode { e.button = &button; return e }
