package view

// Native controls beyond fields and switches: pickers, choices, sliders, steppers, dates, chips,
// progress, menus; and parts that hold state on the phone itself, so switching between them needs
// no request: tabs, disclosures and pages. The JSON is laranative::view's.
//
// An input's value goes with the screen's others when a Submit sends them, under its name; On
// runs an action as soon as it changes (a slider's when the person lets go). Whatever moves with a
// finger moves on the phone, and the app hears only where it ended.

import "math"

// ChoiceOption is one of the choices a select, segmented control, radio group or chips offer.
type ChoiceOption struct {
	value, label   string
	subtitle, icon *string
}

// Choice is a choice that sends value, labelled label.
func Choice(value, label string) ChoiceOption { return ChoiceOption{value: value, label: label} }

func (c ChoiceOption) Subtitle(subtitle string) ChoiceOption { c.subtitle = &subtitle; return c }
func (c ChoiceOption) Icon(name string) ChoiceOption         { c.icon = &name; return c }

func (c ChoiceOption) fields() map[string]any {
	fields := map[string]any{"value": c.value, "label": c.label}
	set(fields, "subtitle", c.subtitle)
	set(fields, "icon", c.icon)
	return fields
}

func options(choices []ChoiceOption) []any {
	out := make([]any, 0, len(choices))
	for _, choice := range choices {
		out = append(out, choice.fields())
	}
	return out
}

func action(fields map[string]any, on *Action) {
	if on != nil {
		fields["on"] = on.fields()
	}
}

// SelectNode is a picker: one of a list, shown as a menu.
type SelectNode struct {
	name                               string
	choices                            []ChoiceOption
	label, value, placeholder, problem *string
	on                                 *Action
}

// Select is a picker named name.
func Select(name string, choices ...ChoiceOption) SelectNode {
	return SelectNode{name: name, choices: choices}
}

func (s SelectNode) fields() map[string]any {
	fields := map[string]any{"name": s.name, "options": options(s.choices)}
	set(fields, "label", s.label)
	set(fields, "value", s.value)
	set(fields, "placeholder", s.placeholder)
	set(fields, "error", s.problem)
	action(fields, s.on)
	return tagged("select", fields)
}

func (s SelectNode) Label(label string) SelectNode { s.label = &label; return s }
func (s SelectNode) Value(value string) SelectNode { s.value = &value; return s }
func (s SelectNode) Placeholder(placeholder string) SelectNode {
	s.placeholder = &placeholder
	return s
}
func (s SelectNode) Error(problem string) SelectNode { s.problem = &problem; return s }
func (s SelectNode) On(action Action) SelectNode     { s.on = &action; return s }

// SegmentedNode is a few choices side by side, one of them on.
type SegmentedNode struct {
	name    string
	choices []ChoiceOption
	value   *string
	on      *Action
}

// Segmented is a segmented control named name.
func Segmented(name string, choices ...ChoiceOption) SegmentedNode {
	return SegmentedNode{name: name, choices: choices}
}

func (s SegmentedNode) fields() map[string]any {
	fields := map[string]any{"name": s.name, "options": options(s.choices)}
	set(fields, "value", s.value)
	action(fields, s.on)
	return tagged("segmented", fields)
}

func (s SegmentedNode) Value(value string) SegmentedNode { s.value = &value; return s }
func (s SegmentedNode) On(action Action) SegmentedNode   { s.on = &action; return s }

// CheckboxNode is a box to tick: it sends true or false.
type CheckboxNode struct {
	name, label string
	value       bool
	subtitle    *string
	on          *Action
}

// Checkbox is a box named name, ticked or not.
func Checkbox(name, label string, checked bool) CheckboxNode {
	return CheckboxNode{name: name, label: label, value: checked}
}

func (c CheckboxNode) fields() map[string]any {
	fields := map[string]any{"name": c.name, "label": c.label, "value": c.value}
	set(fields, "subtitle", c.subtitle)
	action(fields, c.on)
	return tagged("checkbox", fields)
}

func (c CheckboxNode) Subtitle(subtitle string) CheckboxNode { c.subtitle = &subtitle; return c }
func (c CheckboxNode) On(action Action) CheckboxNode         { c.on = &action; return c }

// RadioNode is one of a list, each a row of its own.
type RadioNode struct {
	name           string
	choices        []ChoiceOption
	value, problem *string
	on             *Action
}

// Radio is a radio group named name.
func Radio(name string, choices ...ChoiceOption) RadioNode {
	return RadioNode{name: name, choices: choices}
}

func (r RadioNode) fields() map[string]any {
	fields := map[string]any{"name": r.name, "options": options(r.choices)}
	set(fields, "value", r.value)
	set(fields, "error", r.problem)
	action(fields, r.on)
	return tagged("radio", fields)
}

func (r RadioNode) Value(value string) RadioNode   { r.value = &value; return r }
func (r RadioNode) Error(problem string) RadioNode { r.problem = &problem; return r }
func (r RadioNode) On(action Action) RadioNode     { r.on = &action; return r }

// SliderNode is a slider between min and max: it sends the number it's at.
type SliderNode struct {
	name            string
	min, max, value float64
	step            *float64
	label, unit     *string
	on              *Action
}

// Slider is a slider named name, from min to max, starting at min.
func Slider(name string, min, max float64) SliderNode {
	return SliderNode{name: name, min: min, max: max, value: min}
}

func (s SliderNode) fields() map[string]any {
	fields := map[string]any{"name": s.name, "min": s.min, "max": s.max, "value": s.value}
	set(fields, "step", s.step)
	set(fields, "label", s.label)
	set(fields, "unit", s.unit)
	action(fields, s.on)
	return tagged("slider", fields)
}

func (s SliderNode) Value(value float64) SliderNode { s.value = value; return s }
func (s SliderNode) Step(step float64) SliderNode   { s.step = &step; return s }
func (s SliderNode) Label(label string) SliderNode  { s.label = &label; return s }
func (s SliderNode) Unit(unit string) SliderNode    { s.unit = &unit; return s }

// On acts once the slider's let go.
func (s SliderNode) On(action Action) SliderNode { s.on = &action; return s }

// StepperNode is a whole number, with − and + buttons.
type StepperNode struct {
	name, label    string
	value          int
	min, max, step *int
	on             *Action
}

// Stepper is a stepper named name, at value.
func Stepper(name, label string, value int) StepperNode {
	return StepperNode{name: name, label: label, value: value}
}

func (s StepperNode) fields() map[string]any {
	fields := map[string]any{"name": s.name, "label": s.label, "value": s.value}
	set(fields, "min", s.min)
	set(fields, "max", s.max)
	set(fields, "step", s.step)
	action(fields, s.on)
	return tagged("stepper", fields)
}

func (s StepperNode) Range(min, max int) StepperNode { s.min, s.max = &min, &max; return s }
func (s StepperNode) Step(step int) StepperNode      { s.step = &step; return s }
func (s StepperNode) On(action Action) StepperNode   { s.on = &action; return s }

// DateNode is a date, a time, or both, with the phone's own picker. It sends ISO 8601 text:
// 2026-12-08, 14:30, or 2026-12-08T14:30.
type DateNode struct {
	name, mode                      string
	label, value, min, max, problem *string
	on                              *Action
}

// Date is a date picker named name.
func Date(name string) DateNode { return DateNode{name: name, mode: "date"} }

func (d DateNode) fields() map[string]any {
	fields := map[string]any{"name": d.name, "mode": d.mode}
	set(fields, "label", d.label)
	set(fields, "value", d.value)
	set(fields, "min", d.min)
	set(fields, "max", d.max)
	set(fields, "error", d.problem)
	action(fields, d.on)
	return tagged("date", fields)
}

func (d DateNode) Time() DateNode                { d.mode = "time"; return d }
func (d DateNode) DateTime() DateNode            { d.mode = "datetime"; return d }
func (d DateNode) Label(label string) DateNode   { d.label = &label; return d }
func (d DateNode) Value(value string) DateNode   { d.value = &value; return d }
func (d DateNode) Min(min string) DateNode       { d.min = &min; return d }
func (d DateNode) Max(max string) DateNode       { d.max = &max; return d }
func (d DateNode) Error(problem string) DateNode { d.problem = &problem; return d }
func (d DateNode) On(action Action) DateNode     { d.on = &action; return d }

// ChipsNode is choices as chips, to filter by: it sends a list of the values on, or with Single,
// the one value.
type ChipsNode struct {
	name     string
	choices  []ChoiceOption
	selected []string
	single   bool
	on       *Action
}

// Chips is chips named name.
func Chips(name string, choices ...ChoiceOption) ChipsNode {
	return ChipsNode{name: name, choices: choices}
}

func (c ChipsNode) fields() map[string]any {
	selected := c.selected
	if selected == nil {
		selected = []string{}
	}
	fields := map[string]any{"name": c.name, "options": options(c.choices), "value": selected}
	flag(fields, "single", c.single)
	action(fields, c.on)
	return tagged("chips", fields)
}

func (c ChipsNode) Selected(values ...string) ChipsNode { c.selected = values; return c }
func (c ChipsNode) Single() ChipsNode                   { c.single = true; return c }
func (c ChipsNode) On(action Action) ChipsNode          { c.on = &action; return c }

// ProgressNode is how far along something is, from 0 to 1, or a spinner.
type ProgressNode struct {
	value        *float64
	label, style *string
	tone         Tone
}

// Progress is a bar, value of the way along, from 0 to 1.
func Progress(value float64) ProgressNode {
	value = math.Max(0, math.Min(1, value))
	return ProgressNode{value: &value}
}

// Spinner is that something's under way, for as long as it takes.
func Spinner() ProgressNode { return ProgressNode{style: ptr("circle")} }

func (p ProgressNode) fields() map[string]any {
	fields := map[string]any{}
	set(fields, "value", p.value)
	set(fields, "label", p.label)
	set(fields, "style", p.style)
	tone(fields, p.tone)
	return tagged("progress", fields)
}

func (p ProgressNode) Label(label string) ProgressNode { p.label = &label; return p }
func (p ProgressNode) Circle() ProgressNode            { p.style = ptr("circle"); return p }
func (p ProgressNode) Tone(tone Tone) ProgressNode     { p.tone = tone; return p }

// DisclosureNode is a heading that opens to show what's under it, on the phone.
type DisclosureNode struct {
	title    string
	children []Node
	subtitle *string
	open     bool
}

// Disclosure is a disclosure titled title, holding children.
func Disclosure(title string, children ...Node) DisclosureNode {
	return DisclosureNode{title: title, children: children}
}

func (d DisclosureNode) fields() map[string]any {
	fields := map[string]any{"title": d.title, "children": list(d.children)}
	set(fields, "subtitle", d.subtitle)
	flag(fields, "open", d.open)
	return tagged("disclosure", fields)
}

func (d DisclosureNode) Subtitle(subtitle string) DisclosureNode { d.subtitle = &subtitle; return d }
func (d DisclosureNode) Open() DisclosureNode                    { d.open = true; return d }

// TabPane is one of Tabs' panes.
type TabPane struct {
	value, label string
	children     []Node
	icon         *string
}

// Tab is a pane with value and label, showing children.
func Tab(value, label string, children ...Node) TabPane {
	return TabPane{value: value, label: label, children: children}
}

func (t TabPane) Icon(name string) TabPane { t.icon = &name; return t }

func (t TabPane) fields() map[string]any {
	fields := map[string]any{"value": t.value, "label": t.label, "children": list(t.children)}
	set(fields, "icon", t.icon)
	return fields
}

// TabsNode is panes, one showing at a time, switched on the phone.
type TabsNode struct {
	panes       []TabPane
	name, value *string
	on          *Action
}

// Tabs is panes to switch between.
func Tabs(panes ...TabPane) TabsNode { return TabsNode{panes: panes} }

func (t TabsNode) fields() map[string]any {
	panes := make([]any, 0, len(t.panes))
	for _, pane := range t.panes {
		panes = append(panes, pane.fields())
	}
	fields := map[string]any{"tabs": panes}
	set(fields, "name", t.name)
	set(fields, "value", t.value)
	action(fields, t.on)
	return tagged("tabs", fields)
}

func (t TabsNode) Name(name string) TabsNode   { t.name = &name; return t }
func (t TabsNode) Value(value string) TabsNode { t.value = &value; return t }
func (t TabsNode) On(action Action) TabsNode   { t.on = &action; return t }

// PagerNode is pages swiped between on the phone, with a dot for each.
type PagerNode struct {
	pages  []Node
	name   *string
	value  *int
	height *float64
}

// Pager is pages to swipe between.
func Pager(pages ...Node) PagerNode { return PagerNode{pages: pages} }

func (p PagerNode) fields() map[string]any {
	fields := map[string]any{"pages": list(p.pages)}
	set(fields, "name", p.name)
	set(fields, "value", p.value)
	set(fields, "height", p.height)
	return tagged("pager", fields)
}

func (p PagerNode) Name(name string) PagerNode      { p.name = &name; return p }
func (p PagerNode) Value(page int) PagerNode        { p.value = &page; return p }
func (p PagerNode) Height(height float64) PagerNode { p.height = &height; return p }

// MenuEntry is one of a menu's actions, or an item's swipe action.
type MenuEntry struct {
	label string
	on    Action
	icon  *string
	tone  Tone
}

// MenuItem is an action labelled label.
func MenuItem(label string, on Action) MenuEntry { return MenuEntry{label: label, on: on} }

func (m MenuEntry) Icon(name string) MenuEntry { m.icon = &name; return m }
func (m MenuEntry) Danger() MenuEntry          { m.tone = Danger; return m }

func (m MenuEntry) fields() map[string]any {
	fields := map[string]any{"label": m.label, "on": m.on.fields()}
	set(fields, "icon", m.icon)
	tone(fields, m.tone)
	return fields
}

func entries(items []MenuEntry) []any {
	out := make([]any, 0, len(items))
	for _, item := range items {
		out = append(out, item.fields())
	}
	return out
}

// MenuNode is a button that opens a menu of actions.
type MenuNode struct {
	label *string
	items []MenuEntry
	icon  *string
}

// Menu is a button labelled label that opens a menu of items; with an empty label and an icon, a
// "more" button.
func Menu(label string, items ...MenuEntry) MenuNode { return MenuNode{label: &label, items: items} }

func (m MenuNode) Icon(name string) MenuNode { m.icon = &name; return m }

func (m MenuNode) fields() map[string]any {
	fields := map[string]any{"items": entries(m.items)}
	set(fields, "label", m.label)
	set(fields, "icon", m.icon)
	return tagged("menu", fields)
}

type keyedNode struct {
	key  string
	node Node
}

func (k keyedNode) fields() map[string]any {
	fields := k.node.fields()
	fields["key"] = k.key
	return fields
}

// Keyed names node by key from one load of its screen to the next, such as a row by its record's
// id, so the phone animates what's new, gone or moved rather than drawing the screen anew.
func Keyed(key string, node Node) Node { return keyedNode{key: key, node: node} }
