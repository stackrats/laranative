# Templates

A screen can be a template in `resources/views`, rendered by MiniJinja as a page's view is. This page covers where templates live, how markup becomes a screen, and the template language: loops, conditions, layouts, includes, filters and the session.

## Where the file lives

`screen("places.index", data)` renders `resources/views/places/index.html`. Dots are folders, and the name leaves off `.html`, as Laravel's view names do.

```rust title="src/http/handlers/places.rs"
use laranative::view::{Screen, screen};
use laravel::view::data;

use crate::models::Place;

pub async fn index() -> laravel::Result<Screen> {
    let places = Place::query().latest(Place::created_at).get().await?;

    screen("places.index", data! { places })
}
```

A screen with nothing to pass it takes `()`: `screen("about", ())`.

`screen` fails with a 500, as a page's view does, when the view can't be found or rendered, or what it renders isn't a screen's markup. The error names the line.

The phone app carries `resources/views`, `--native-only` builds included. Under `laranative dev`, your computer renders them, so an edit shows the next time the screen loads.

## From markup to a screen

What a template renders is markup: one `<screen>`, holding the screen's parts.

```html title="resources/views/places/index.html"
<screen title="Places" accent="#0d9488" refreshable>
    <action icon="add" label="Drop a waypoint" submit="/waypoints"/>
    <text muted>Where you've been.</text>
    <section title="Nearby">
        {% for place in places %}
        <item key="place-{{ place.id }}" icon="place" subtitle="{{ place.note }}"
              visit="/places/{{ place.id }}">{{ place.name }}</item>
        {% endfor %}
    </section>
</screen>
```

- **Elements are builders**, named as they are: `item` is `<item>`, `rich_text` is `<richtext>`, `menu_item` is `<menu-item>`, `tab_item` is `<tab-item>`.
- **Attributes are their methods**: `full_width` is `full-width`, `refresh_parent` is `refresh-parent`.
- **What's between the tags is what it says**: a text's words, a button's label, an item's title. Runs of spaces and line breaks are one space, as in HTML, and `<br/>` starts a new line.
- **An attribute with no value is a switch**: `<text muted>`. `="true"` and `="false"` say so too, which is what `checked="{{ settings.digest }}"` renders.
- **An attribute left empty isn't there.** `detail="{{ 'Pinned' if row.pinned }}"` gives only a pinned row a detail.
- **An element that holds others can't hold loose words**: put them in a `<text>`.
- **Every element takes a `key`**: [Keys and animation](native-screens.md#keys-and-animation).
- **The screen's own parts** are elements in the `<screen>` too: `<action>`, `<floating>`, `<search>`, `<tab-bar>`, `<message-action>` and `<reload-on>`.

A tap's action is an attribute as well: `visit`, `submit` or `open` with a URL, or `back` or `reload`, one to an element, with `method`, `replace`, `push`, `refresh-parent`, `sheet` and `tab` to say how. `confirm` and `prompt` ask first: [Forms](forms.md#confirmations). [Components](components.md) lists every element with its attributes.

Values are escaped as a page's are, and the markup reads entities such as `&amp;` back as the characters they were, so a place called “Fish & Chips” shows as it should.

## The template language

MiniJinja is Jinja's template language, in Rust. Laravel Rust's views use it, with Laravel's own functions added.

### Values

```html
<item subtitle="{{ place.note }}">{{ place.name }}</item>
```

A value that's `none` renders as nothing, and `true` and `false` render as words, so they suit switches.

### Loops

```html
<section title="Your quests">
    {% for quest in quests %}
    <item key="quest-{{ quest.id }}" icon="map" visit="/quests/{{ quest.id }}">{{ quest.name }}</item>
    {% endfor %}
</section>
```

In a loop, `loop.index` counts from 1, `loop.index0` from 0, and `loop.first`, `loop.last` and `loop.length` say where it's up to.

### Conditions

```html
{% if not rows %}
<empty icon="search" title="Nothing found" message="Nothing's called “{{ q }}”."/>
{% endif %}
```

`{% if %}`, `{% elif %}`, `{% else %}` and `{% endif %}` work as you'd expect, and there's an inline form for attributes and words:

```html
<menu-item icon="star" submit="/rows/{{ row.id }}/pin">{{ "Unpin" if row.pinned else "Pin" }}</menu-item>
```

### Layouts

A layout holds what several screens share: their colour, their message, their tab bar. Screens extend it, and fill in its blocks:

```html title="resources/views/layouts/screen.html"
<screen title="{% block title %}{% endblock %}" accent="#0d9488" message="{{ session('status') }}">
    {% block tabs %}
    <tab-bar>
        <tab-item icon="list" url="/">Components</tab-item>
        <tab-item icon="navigation" url="/navigation">Navigation</tab-item>
        <tab-item icon="info" url="/about">About</tab-item>
    </tab-bar>
    {% endblock %}
    {% block actions %}{% endblock %}
    {% block body %}{% endblock %}
</screen>
```

```html title="resources/views/about.html"
{% extends "layouts.screen" %}

{% block title %}About{% endblock %}

{% block body %}
    <text muted>A Laravel Rust app whose routes answer with native screens.</text>
{% endblock %}
```

A layout can extend another. Gallery's sheets extend `layouts.screen` and leave its tab bar out:

```html title="resources/views/layouts/sheet.html"
{% extends "layouts.screen" %}

{% block tabs %}{% endblock %}
```

### Includes

`{% include %}` puts another view in place, with the same values, the loop's included:

```html title="resources/views/places/row.html"
<item key="place-{{ place.id }}" icon="place" visit="/places/{{ place.id }}">{{ place.name }}</item>
```

```html
<section title="Nearby">
    {% for place in places %}
    {% include "places.row" %}
    {% endfor %}
</section>
```

### Filters

Laravel Rust adds these to MiniJinja's own (such as `length`, `upper`, `lower`, `default` and `join`):

| Filter | What it gives |
| --- | --- |
| `{{ quest.starts_at\|date }}` | The date, as `December 8, 2026`, in UTC |
| `{{ quest.starts_at\|date("%b %-d, %H:%M") }}` | The date, in strftime's format |
| `{{ quest.starts_at\|date(tz="Pacific/Auckland") }}` | The date, in that time zone |
| `{{ note.updated_at\|for_humans }}` | How long ago, in words |
| `{{ note.updated_at\|compact_for_humans }}` | The same, shorter |

### Functions

| Function | What it gives |
| --- | --- |
| `session('status')` | A value in the session, such as a status the last request flashed |
| `old('title')` | What was sent for a field, after a redirect back with errors |
| `error('title')` | The first validation error for a field, after a redirect back |
| `url('/places')` | The app's address for a path |
| `route('places.show', place.id)` | A named route's address |
| `app_name` | The app's name (a value, not a function) |

[Forms](forms.md#validation-errors) says when `old()` and `error()` are needed: on native screens, the phone shows validation errors by itself.

### Comments

`{# … #}` is a template comment, left out of what renders. `<!-- … -->` is a markup comment, which the screen ignores too.

## Compared with Blade

If you know Blade, most of it maps across:

| Blade | Screen templates |
| --- | --- |
| `{{ $place->name }}` | `{{ place.name }}` |
| `@foreach ($places as $place)` … `@endforeach` | `{% for place in places %}` … `{% endfor %}` |
| `$loop->iteration`, `$loop->index` | `loop.index`, `loop.index0` |
| `@if` … `@elseif` … `@else` … `@endif` | `{% if %}` … `{% elif %}` … `{% else %}` … `{% endif %}` |
| `@extends('layouts.screen')` | `{% extends "layouts.screen" %}` |
| `@section('body')` … `@endsection`, `@yield('body')` | `{% block body %}` … `{% endblock %}`, in both |
| `@include('places.row')` | `{% include "places.row" %}` |
| `session('status')`, `old('title')` | `session('status')`, `old('title')` |
| `@error('title') {{ $message }} @enderror` | `error('title')` |
| `{{-- a comment --}}` | `{# a comment #}` |
| HTML elements and components | The screen's elements: `<section>`, `<item>`, `<button>` |

## In Laravel Go

Laravel Go supports screen templates too, with `view.Template` and Go's `html/template` language, using the same screen markup elements and attributes. [Templates in Laravel Go](go.md#templates)
