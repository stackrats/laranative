//! Native screens ([`laranative::view`]): what the bridge does with a route that answers with one,
//! and with the taps on one.
//!
//! A page load that gets a screen gets a small page holding it instead, which the native side
//! reads as the page loads and draws; a browser shows a plain rendering of it. A tap sends
//! [`laranative::view::ACTION`], which [`act`] turns into a request through the same browser the
//! webview uses, so the session is the same, and whose answer goes back to the phone: a screen to
//! show, a page for the webview, or the errors for a form.

use std::time::Instant;

use base64::Engine;
use bytes::Bytes;
use http::header::{ACCEPT, CONTENT_TYPE, ORIGIN, REFERER};
use http::{Method, Request, Response, StatusCode};
use laranative::Bridge;
use laranative::view::{CONTENT_TYPE as SCREEN_TYPE, SCREEN_REQUEST_HEADER};
use serde_json::{Map, Value, json};

use crate::browser::{Browser, LOCATION_HEADER, REDIRECTED_HEADER};

/// What native screens' requests accept: a screen, or JSON (so validation errors come as JSON),
/// or a page.
const SCREEN_ACCEPT: &str = "application/vnd.laranative.screen+json, application/json;q=0.9, text/html;q=0.8";

/// Images sent with a screen, together, at most: more than that and the rest load as they can.
const INLINE_LIMIT: usize = 24 * 1024 * 1024;

pub(crate) fn is_screen(response: &Response<Bytes>) -> bool {
    content_type(response).starts_with(SCREEN_TYPE)
}

fn content_type(response: &Response<Bytes>) -> &str {
    response.headers().get(CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or("")
}

/// Whether Laravel refused the request for its CSRF token, as the session's expired: a `403` that
/// says `X-CSRF-Error: token-mismatch`, which tells it from the app's own, such as a policy's.
pub(crate) fn is_token_mismatch(headers: &http::HeaderMap) -> bool {
    headers.get("x-csrf-error").is_some_and(|value| value.as_bytes() == b"token-mismatch")
}

/// The status the phones say "The page expired" for. Laravel answered a CSRF token that didn't
/// match with a `419` before it answered with a `403` and `X-CSRF-Error`, so it's what the bridges
/// already on phones, LaraNative Dev's included, know it by.
const EXPIRED: u16 = 419;

/// Inertia's answer that has the browser load `url` as a page: a native screen isn't an Inertia
/// page.
pub(crate) fn inertia_visit(url: &str) -> Response<Bytes> {
    Response::builder()
        .status(StatusCode::CONFLICT)
        .header("x-inertia-location", url)
        .body(Bytes::new())
        .unwrap_or_default()
}

/// Put the images the screen takes from the app's own routes into it, as `data:` URLs: the phone
/// can't load them by itself, since the app has no server.
pub(crate) async fn inline_images(browser: &Browser, screen: &mut Value) {
    let mut sources = Vec::new();
    collect_images(screen, &mut sources);
    if sources.is_empty() {
        return;
    }

    let mut loaded = std::collections::HashMap::new();
    let mut total = 0;
    for source in sources {
        if loaded.contains_key(&source) || total > INLINE_LIMIT {
            continue;
        }
        let Some(path) = browser.app_path(&source) else { continue };
        let Ok(request) = Request::get(path.as_str()).header(ACCEPT, "image/*").body(Bytes::new()) else { continue };
        let response = browser.dispatch(request).await;
        let kind = content_type(&response).to_owned();
        if response.status() != StatusCode::OK || !kind.starts_with("image/") {
            tracing::debug!(%source, status = response.status().as_u16(), "a screen's image didn't load");
            continue;
        }
        total += response.body().len();
        let data = base64::engine::general_purpose::STANDARD.encode(response.body());
        loaded.insert(source, format!("data:{kind};base64,{data}"));
    }

    replace_images(screen, &loaded);
}

fn collect_images(value: &Value, sources: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            if object.get("type").and_then(Value::as_str) == Some("image")
                && let Some(source) = object.get("src").and_then(Value::as_str)
                && !source.starts_with("data:")
            {
                sources.push(source.to_owned());
            }
            object.values().for_each(|value| collect_images(value, sources));
        }
        Value::Array(values) => values.iter().for_each(|value| collect_images(value, sources)),
        _ => {}
    }
}

fn replace_images(value: &mut Value, loaded: &std::collections::HashMap<String, String>) {
    match value {
        Value::Object(object) => {
            if object.get("type").and_then(Value::as_str) == Some("image")
                && let Some(data) = object.get("src").and_then(Value::as_str).and_then(|source| loaded.get(source))
            {
                object.insert("src".to_owned(), Value::String(data.clone()));
            }
            object.values_mut().for_each(|value| replace_images(value, loaded));
        }
        Value::Array(values) => values.iter_mut().for_each(|value| replace_images(value, loaded)),
        _ => {}
    }
}

/// The page a page load of a screen gets: the screen, for the phone to draw as the page loads, and,
/// with `for_browsers`, a plain rendering of it for a browser. A phone's own app has no use for
/// that, and the webview would show it for a moment before the screen covers it.
pub(crate) fn host_page(screen: &Value, path: &str, for_browsers: bool) -> Response<Bytes> {
    let scheme = match screen.get("scheme").and_then(Value::as_str) {
        Some("dark") => "dark",
        Some("light") => "light",
        _ => "light dark",
    };
    let accent = screen.get("accent").and_then(Value::as_str).filter(|accent| is_color(accent)).unwrap_or("#2563eb");
    let title = screen.get("title").and_then(Value::as_str).unwrap_or("");
    let data = json!({ "screen": screen, "url": path });
    // JSON in a script, which can't end the script early...
    let data = serde_json::to_string(&data).unwrap_or_default().replace('<', "\\u003c");

    let mut body = String::new();
    if let Some(nodes) = screen.get("body").and_then(Value::as_array).filter(|_| for_browsers) {
        for node in nodes {
            preview(node, &mut body);
        }
    }
    let mut actions = String::new();
    for action in screen.get("actions").and_then(Value::as_array).into_iter().flatten() {
        let label = action.get("label").and_then(Value::as_str).unwrap_or("");
        actions.push_str(&control(action.get("on"), &escape(label), "tool"));
    }
    // The search field, as a form that loads the screen with what's typed...
    let search = screen
        .get("search")
        .filter(|_| for_browsers)
        .map(|search| {
            let text = |key: &str| escape(search.get(key).and_then(Value::as_str).unwrap_or(""));
            format!(
                "<input class=\"search\" type=\"search\" name=\"{}\" placeholder=\"{}\" value=\"{}\" \
                 formmethod=\"get\" onkeydown=\"if(event.key==='Enter'){{event.preventDefault();\
                 location.search=new URLSearchParams({{[this.name]:this.value}})}}\">",
                text("name"),
                text("placeholder"),
                text("value")
            )
        })
        .unwrap_or_default();
    // The tab bar, as links along the bottom...
    let tabs = screen.get("tab_bar").and_then(Value::as_array).filter(|tabs| for_browsers && !tabs.is_empty());
    let mut tab_bar = String::new();
    if let Some(tabs) = tabs {
        let showing = showing_tab(tabs, path);
        tab_bar.push_str("<nav class=\"tabbar\">");
        for (index, tab) in tabs.iter().enumerate() {
            let text = |key: &str| escape(tab.get(key).and_then(Value::as_str).unwrap_or(""));
            let badge = tab.get("badge").and_then(Value::as_str).map(|badge| format!(" <b>{}</b>", escape(badge)));
            let current = if showing == Some(index) { " aria-current=\"page\"" } else { "" };
            let label = text("label");
            let badge = badge.unwrap_or_default();
            if let Some(href) = tab.get("url").and_then(Value::as_str).and_then(safe_url).map(escape) {
                tab_bar.push_str(&format!("<a href=\"{href}\"{current}>{label}{badge}</a>"));
            } else {
                tab_bar.push_str(&format!("<span{current}>{label}{badge}</span>"));
            }
        }
        tab_bar.push_str("</nav>");
    }

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<meta name="color-scheme" content="{scheme}">
<title>{title}</title>
<script id="laranative-screen" type="application/json">{data}</script>
<style>{PREVIEW_STYLE}:root{{--accent:{accent}}}</style>
</head>
<body>
<form class="screen" method="post">
<header><h1>{title}</h1><nav>{actions}</nav></header>
{search}
{body}
</form>
{tab_bar}
</body>
</html>"#,
        title = escape(title),
    );

    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "text/html; charset=utf-8")
        .header(http::header::CACHE_CONTROL, "no-store")
        .body(Bytes::from(html))
        .unwrap_or_default()
}

/// Which of a tab bar's `tabs` a screen at `path` is part of: the one marked `selected`, or else
/// the one whose URL is the longest that the path is, or starts with as a directory. The phones
/// choose the same way.
fn showing_tab(tabs: &[Value], path: &str) -> Option<usize> {
    if let Some(index) = tabs.iter().position(|tab| tab.get("selected") == Some(&Value::Bool(true))) {
        return Some(index);
    }
    let path = path.split(['?', '#']).next().unwrap_or("/");
    tabs.iter()
        .enumerate()
        .filter_map(|(index, tab)| {
            let url = tab.get("url").and_then(Value::as_str)?;
            let url = url.split(['?', '#']).next().unwrap_or(url).trim_end_matches('/');
            let matches = path.trim_end_matches('/') == url || path.starts_with(&format!("{url}/")) && !url.is_empty();
            matches.then_some((index, url.len()))
        })
        .max_by_key(|(_, length)| *length)
        .map(|(index, _)| index)
}

/// A screen in a browser: the phone draws it natively instead, and covers this before it shows.
const PREVIEW_STYLE: &str = "
*{box-sizing:border-box}
body{margin:0;font:16px/1.45 system-ui,sans-serif;background:Canvas;color:CanvasText}
.screen{max-width:640px;margin:0 auto;padding:0 16px 48px;opacity:0;animation:appear .2s .5s forwards}
@keyframes appear{to{opacity:1}}
header{display:flex;align-items:center;gap:12px;padding:20px 0 12px}
h1{flex:1;margin:0;font-size:28px}
h2{margin:24px 4px 8px;font-size:14px;font-weight:600;opacity:.6}
.group{border-radius:14px;background:color-mix(in srgb,CanvasText 6%,Canvas);overflow:hidden}
.group>*+*{border-top:1px solid color-mix(in srgb,CanvasText 10%,Canvas)}
.item{display:flex;align-items:center;gap:12px;padding:12px 14px;color:inherit;text-decoration:none;width:100%;border:0;background:none;font:inherit;text-align:start}
.item img{width:44px;height:44px;border-radius:8px;object-fit:cover}
.item .grow{flex:1}.item small,.muted,.footer{opacity:.6}.footer{margin:6px 4px;font-size:13px}
.danger{color:#dc2626}.success{color:#16a34a}.warning{color:#d97706}.accent{color:var(--accent)}
.title{font-size:24px;font-weight:700}.headline{font-size:18px;font-weight:600}.caption{font-size:13px}
.row{display:flex;align-items:center;gap:8px}.column{display:flex;flex-direction:column;gap:8px}
.card{display:block;padding:16px;border-radius:16px;background:color-mix(in srgb,CanvasText 6%,Canvas);color:inherit;text-decoration:none}
img.image{display:block;width:100%;object-fit:cover}
.button{display:inline-block;padding:10px 18px;border-radius:999px;border:0;background:var(--accent);color:#fff;font:inherit;font-weight:600;text-decoration:none}
.button.tonal{background:color-mix(in srgb,var(--accent) 18%,Canvas);color:var(--accent)}
.button.outlined{background:none;border:1px solid currentColor;color:var(--accent)}.button.text{background:none;color:var(--accent)}
.button.danger{background:#dc2626;color:#fff}.button.full{display:block;width:100%;text-align:center}
.tool{border:0;background:none;color:var(--accent);font:inherit;font-weight:600;text-decoration:none}
label.field{display:block;padding:10px 14px}label.field input,label.field textarea{display:block;width:100%;margin-top:4px;padding:8px 10px;border-radius:8px;border:1px solid color-mix(in srgb,CanvasText 20%,Canvas);font:inherit;background:Canvas;color:inherit}
.badge{display:inline-block;padding:2px 10px;border-radius:999px;font-size:13px;font-weight:600;background:color-mix(in srgb,currentColor 15%,Canvas)}
.empty{text-align:center;padding:48px 16px}
.richtext{padding:12px 14px;border-radius:12px;border:1px solid color-mix(in srgb,CanvasText 20%,Canvas)}.richtext li{margin-left:20px}
hr{border:0;border-top:1px solid color-mix(in srgb,CanvasText 12%,Canvas);margin:12px 0}
label.field select,label.field input[type=range]{display:block;width:100%;margin-top:4px}
.segmented{display:flex;border-radius:10px;padding:2px;background:color-mix(in srgb,CanvasText 8%,Canvas)}
.segmented label{flex:1;text-align:center;padding:6px;border-radius:8px}.segmented input{display:none}
.segmented label:has(input:checked){background:Canvas;font-weight:600}
.chips{display:flex;flex-wrap:wrap;gap:8px}.chip{padding:6px 12px;border-radius:8px;border:1px solid color-mix(in srgb,CanvasText 20%,Canvas)}
.chip input{display:none}.chip:has(input:checked){background:color-mix(in srgb,var(--accent) 18%,Canvas);border-color:var(--accent)}
progress{width:100%;accent-color:var(--accent)}
details{border-radius:14px;background:color-mix(in srgb,CanvasText 6%,Canvas);padding:12px 14px}details>summary{cursor:pointer;font-weight:600}
details[open]>summary{margin-bottom:8px}.menu{display:inline-block;padding:0;background:none}.menu>summary{list-style:none}
.pager{display:flex;overflow-x:auto;scroll-snap-type:x mandatory;gap:12px}.pager>.page{flex:0 0 100%;scroll-snap-align:start}
body:has(.tabbar) .screen{padding-bottom:96px}
.search{display:block;width:100%;margin:0 0 12px;padding:10px 16px;border-radius:999px;border:0;font:inherit;background:color-mix(in srgb,CanvasText 8%,Canvas);color:inherit}
.grid{display:grid}.grid img.image{aspect-ratio:1;height:auto}.tapped{display:block}
.video{display:block;width:100%;border-radius:16px;background:#000}
.tabbar{position:fixed;inset:auto 0 0;display:flex;justify-content:center;gap:4px;padding:8px 8px calc(8px + env(safe-area-inset-bottom));background:color-mix(in srgb,CanvasText 5%,Canvas);border-top:1px solid color-mix(in srgb,CanvasText 10%,Canvas)}
.tabbar a{flex:0 1 160px;padding:8px;border-radius:12px;text-align:center;color:inherit;text-decoration:none;font-size:14px;opacity:.7}
.tabbar a[aria-current]{opacity:1;font-weight:600;color:var(--accent);background:color-mix(in srgb,var(--accent) 14%,Canvas)}
.tabbar b{display:inline-block;min-width:18px;margin-left:4px;padding:0 5px;border-radius:9px;background:#dc2626;color:#fff;font-size:11px}
";

/// A rich text delta, as HTML: its lines, as paragraphs, headings and list items, and their text,
/// bold, italic, underlined or struck through.
fn rich_text(delta: Option<&Value>, html: &mut String) {
    let mut line = String::new();
    for op in delta.and_then(Value::as_array).into_iter().flatten() {
        let Some(insert) = op.get("insert").and_then(Value::as_str) else { continue };
        let attributes = op.get("attributes");
        let set = |key: &str| {
            attributes
                .and_then(|attributes| attributes.get(key))
                .is_some_and(|value| value.as_bool() != Some(false) && !value.is_null())
        };
        let mut pieces = insert.split('\n').peekable();
        while let Some(piece) = pieces.next() {
            if !piece.is_empty() {
                let mut text = escape(piece);
                for (key, tag) in [("bold", "strong"), ("italic", "em"), ("underline", "u"), ("strike", "s")] {
                    if set(key) {
                        text = format!("<{tag}>{text}</{tag}>");
                    }
                }
                line.push_str(&text);
            }
            // A line ends here, with the line's own formatting on its newline...
            if pieces.peek().is_some() {
                let header = attributes.and_then(|attributes| attributes.get("header")).and_then(Value::as_i64);
                let list = attributes.and_then(|attributes| attributes.get("list")).and_then(Value::as_str);
                let tag = match (header, list) {
                    (Some(level @ 1..=3), _) => format!("h{}", level + 1),
                    (_, Some(_)) => "li".to_owned(),
                    _ => "p".to_owned(),
                };
                html.push_str(&format!("<{tag}>{line}</{tag}>"));
                line.clear();
            }
        }
    }
    if !line.is_empty() {
        html.push_str(&format!("<p>{line}</p>"));
    }
}

/// `node`, as HTML, onto `html`.
fn preview(node: &Value, html: &mut String) {
    let text = |key: &str| node.get(key).and_then(Value::as_str).map(escape).unwrap_or_default();
    let tone = safe_token(node.get("tone"));
    let children = |html: &mut String| {
        for child in node.get("children").and_then(Value::as_array).into_iter().flatten() {
            preview(child, html);
        }
    };

    match node.get("type").and_then(Value::as_str).unwrap_or("") {
        "text" => {
            let style = safe_token(node.get("style"));
            let words = if node.get("markdown") == Some(&Value::Bool(true)) {
                markdown(node.get("text").and_then(Value::as_str).unwrap_or(""))
            } else {
                text("text")
            };
            html.push_str(&format!("<p class=\"{style} {tone}\">{words}</p>"));
        }
        // Rich text, as it reads: the phone edits it...
        "richtext" => {
            html.push_str("<div class=\"richtext\">");
            rich_text(node.get("value"), html);
            html.push_str("</div>");
        }
        // A clock, as it reads now: the phone keeps it ticking...
        "clock" => {
            let style = safe_token(node.get("style"));
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or_default());
            let reading = match (node.get("until").and_then(Value::as_i64), node.get("since").and_then(Value::as_i64)) {
                (Some(until), _) if until <= now && node.get("done").is_some() => text("done"),
                (Some(until), _) => laranative::view::clock_text(until - now),
                (None, Some(since)) => laranative::view::clock_text(now - since),
                (None, None) => String::new(),
            };
            html.push_str(&format!("<p class=\"{style} {tone}\">{reading}</p>"));
        }
        "image" => {
            let height = node
                .get("height")
                .and_then(Value::as_f64)
                .map(|height| format!("height:{height}px;"))
                .unwrap_or_default();
            let corner = node
                .get("corner")
                .and_then(Value::as_f64)
                .map(|corner| format!("border-radius:{corner}px;"))
                .unwrap_or_default();
            let image = format!(
                "<img class=\"image\" src=\"{}\" alt=\"{}\" style=\"{height}{corner}\">",
                text("src"),
                text("alt")
            );
            if node.get("on").is_some() {
                html.push_str(&control(node.get("on"), &image, "tapped"));
            } else {
                html.push_str(&image);
            }
        }
        "video" => {
            let aspect = node.get("aspect").and_then(Value::as_f64).unwrap_or(16.0 / 9.0);
            let flag = |key: &str, attribute: &str| {
                if node.get(key) == Some(&Value::Bool(true)) { format!(" {attribute}") } else { String::new() }
            };
            html.push_str(&format!(
                "<video class=\"video\" src=\"{}\" style=\"aspect-ratio:{aspect}\" controls playsinline{}{}{}></video>",
                text("src"),
                flag("autoplay", "autoplay"),
                flag("muted", "muted"),
                flag("loop", "loop")
            ));
        }
        // A map, as its places, each opening OpenStreetMap there: the phone draws the map...
        "map" => {
            html.push_str("<div class=\"group map\">");
            for pin in node.get("pins").and_then(Value::as_array).into_iter().flatten() {
                let number = |key: &str| pin.get(key).and_then(Value::as_f64).unwrap_or_default();
                let title = pin
                    .get("title")
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("{:.4}, {:.4}", number("latitude"), number("longitude")), escape);
                html.push_str(&format!(
                    "<a class=\"item\" href=\"https://www.openstreetmap.org/?mlat={0}&amp;mlon={1}#map=16/{0}/{1}\" \
                     target=\"_blank\" rel=\"noopener\"><span class=\"grow\">📍 {title}</span><small>{2}</small></a>",
                    number("latitude"),
                    number("longitude"),
                    pin.get("subtitle").and_then(Value::as_str).map(escape).unwrap_or_default()
                ));
            }
            html.push_str("</div>");
        }
        "grid" => {
            let columns = node.get("columns").and_then(Value::as_u64).unwrap_or(2).max(1);
            let spacing = node.get("spacing").and_then(Value::as_f64).unwrap_or(8.0);
            html.push_str(&format!(
                "<div class=\"grid\" style=\"grid-template-columns:repeat({columns},minmax(0,1fr));gap:{spacing}px\">"
            ));
            children(html);
            html.push_str("</div>");
        }
        "icon" => {}
        "row" => {
            html.push_str("<div class=\"row\">");
            children(html);
            html.push_str("</div>");
        }
        "column" => {
            html.push_str("<div class=\"column\">");
            children(html);
            html.push_str("</div>");
        }
        "card" => {
            let mut inner = String::new();
            for child in node.get("children").and_then(Value::as_array).into_iter().flatten() {
                preview(child, &mut inner);
            }
            html.push_str(&control(node.get("on"), &inner, "card"));
        }
        "section" => {
            let title = text("title");
            if !title.is_empty() {
                html.push_str(&format!("<h2>{title}</h2>"));
            }
            html.push_str("<div class=\"group\">");
            children(html);
            html.push_str("</div>");
            let footer = text("footer");
            if !footer.is_empty() {
                html.push_str(&format!("<p class=\"footer\">{footer}</p>"));
            }
            // Its next rows, a page at a time, as a paginator's links are...
            if let Some(more) = node.get("more").and_then(Value::as_str).and_then(safe_url).map(escape) {
                html.push_str(&format!("<p class=\"footer\"><a href=\"{more}\">More</a></p>"));
            }
        }
        "item" => {
            let mut inner = String::new();
            if let Some(leading) =
                node.get("leading").filter(|leading| leading.get("type").and_then(Value::as_str) == Some("image"))
            {
                let source = leading.get("src").and_then(Value::as_str).map(escape).unwrap_or_default();
                inner.push_str(&format!("<img src=\"{source}\" alt=\"\">"));
            }
            inner.push_str(&format!("<span class=\"grow {tone}\">{}", text("title")));
            let subtitle = text("subtitle");
            if !subtitle.is_empty() {
                inner.push_str(&format!("<br><small>{subtitle}</small>"));
            }
            inner.push_str("</span>");
            let detail = text("detail");
            if !detail.is_empty() {
                inner.push_str(&format!("<small>{detail}</small>"));
            }
            if node.get("on").is_some_and(|on| on.get("type").and_then(Value::as_str) == Some("visit")) {
                inner.push_str("<small>›</small>");
            }
            // Its menu's and swipe actions, beside it: the phone has them on a long press or a swipe...
            if node.get("menu").is_some() || node.get("swipe").is_some() {
                html.push_str("<div class=\"row\">");
                html.push_str(&control(node.get("on"), &inner, "item"));
                html.push_str("<details class=\"menu\"><summary class=\"tool\">…</summary>");
                menu_items(node.get("menu"), html);
                menu_items(node.get("swipe"), html);
                html.push_str("</details></div>");
            } else {
                html.push_str(&control(node.get("on"), &inner, "item"));
            }
        }
        "button" => {
            let style = safe_token(node.get("style"));
            let full = if node.get("full").and_then(Value::as_bool) == Some(true) { "full" } else { "" };
            html.push_str(&control(node.get("on"), &text("label"), &format!("button {style} {tone} {full}")));
        }
        "field" => {
            let input = match node.get("input").and_then(Value::as_str) {
                Some("multiline") => format!(
                    "<textarea name=\"{}\" placeholder=\"{}\">{}</textarea>",
                    text("name"),
                    text("placeholder"),
                    text("value")
                ),
                kind => {
                    let kind = match kind {
                        Some("email") => "email",
                        Some("number") => "number",
                        Some("password") => "password",
                        _ => "text",
                    };
                    format!(
                        "<input type=\"{kind}\" name=\"{}\" value=\"{}\" placeholder=\"{}\">",
                        text("name"),
                        text("value"),
                        text("placeholder")
                    )
                }
            };
            let error = text("error");
            let error =
                if error.is_empty() { String::new() } else { format!("<small class=\"danger\">{error}</small>") };
            html.push_str(&format!("<label class=\"field\">{}{input}{error}</label>", text("label")));
        }
        "toggle" => {
            let checked = if node.get("value").and_then(Value::as_bool) == Some(true) { " checked" } else { "" };
            html.push_str(&format!(
                "<label class=\"item\"><span class=\"grow\">{}</span><input type=\"checkbox\" name=\"{}\" value=\"1\"{checked}></label>",
                text("label"),
                text("name")
            ));
        }
        "spacer" => html.push_str("<div style=\"height:16px\"></div>"),
        "divider" => html.push_str("<hr>"),
        "badge" => html.push_str(&format!("<span class=\"badge {tone}\">{}</span>", text("text"))),
        "empty" => html.push_str(&format!(
            "<div class=\"empty\"><p class=\"headline\">{}</p><p class=\"muted\">{}</p></div>",
            text("title"),
            text("message")
        )),
        _ => preview_control(node, html),
    }
}

/// The choices a select, segmented control, radio group or chips offer: (value, label, subtitle).
fn choices(node: &Value) -> Vec<(String, String, String)> {
    let text = |choice: &Value, key: &str| choice.get(key).and_then(Value::as_str).map(escape).unwrap_or_default();
    node.get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|choice| (text(choice, "value"), text(choice, "label"), text(choice, "subtitle")))
        .collect()
}

/// The controls beyond fields and switches, as the browser's own: a select, radios, a range, a
/// date, a progress bar, details for what opens and closes.
fn preview_control(node: &Value, html: &mut String) {
    let text = |key: &str| node.get(key).and_then(Value::as_str).map(escape).unwrap_or_default();
    let number = |key: &str| node.get(key).and_then(Value::as_f64).map(|number| number.to_string()).unwrap_or_default();
    let name = text("name");
    let value = node.get("value").and_then(Value::as_str).map(escape).unwrap_or_default();
    let checked = |is: bool| if is { " checked" } else { "" };
    let error = text("error");
    let error = if error.is_empty() { String::new() } else { format!("<small class=\"danger\">{error}</small>") };
    let nodes = |values: Option<&Value>, html: &mut String| {
        for child in values.and_then(Value::as_array).into_iter().flatten() {
            preview(child, html);
        }
    };

    match node.get("type").and_then(Value::as_str).unwrap_or("") {
        "select" => {
            let mut options = String::new();
            if value.is_empty() {
                options.push_str(&format!("<option value=\"\">{}</option>", text("placeholder")));
            }
            for (choice, label, _) in choices(node) {
                let selected = if choice == value { " selected" } else { "" };
                options.push_str(&format!("<option value=\"{choice}\"{selected}>{label}</option>"));
            }
            html.push_str(&format!(
                "<label class=\"field\">{}<select name=\"{name}\">{options}</select>{error}</label>",
                text("label")
            ));
        }
        "segmented" => {
            html.push_str("<div class=\"segmented\">");
            for (index, (choice, label, _)) in choices(node).into_iter().enumerate() {
                let on = choice == value || (value.is_empty() && index == 0);
                html.push_str(&format!(
                    "<label><input type=\"radio\" name=\"{name}\" value=\"{choice}\"{}>{label}</label>",
                    checked(on)
                ));
            }
            html.push_str("</div>");
        }
        "radio" => {
            html.push_str("<div class=\"group\">");
            for (choice, label, subtitle) in choices(node) {
                let subtitle = if subtitle.is_empty() { String::new() } else { format!("<br><small>{subtitle}</small>") };
                html.push_str(&format!(
                    "<label class=\"item\"><span class=\"grow\">{label}{subtitle}</span><input type=\"radio\" name=\"{name}\" value=\"{choice}\"{}></label>",
                    checked(choice == value)
                ));
            }
            html.push_str(&format!("</div>{error}"));
        }
        "checkbox" => {
            let subtitle = text("subtitle");
            let subtitle = if subtitle.is_empty() { String::new() } else { format!("<br><small>{subtitle}</small>") };
            html.push_str(&format!(
                "<label class=\"item\"><input type=\"checkbox\" name=\"{name}\" value=\"1\"{}><span class=\"grow\">{}{subtitle}</span></label>",
                checked(node.get("value").and_then(Value::as_bool) == Some(true)),
                text("label")
            ));
        }
        "slider" => {
            let step = node.get("step").and_then(Value::as_f64).map_or_else(|| "any".to_owned(), |step| step.to_string());
            html.push_str(&format!(
                "<label class=\"field\">{} <output>{}{}</output><input type=\"range\" name=\"{name}\" min=\"{}\" max=\"{}\" step=\"{step}\" value=\"{}\"></label>",
                text("label"),
                number("value"),
                text("unit"),
                number("min"),
                number("max"),
                number("value")
            ));
        }
        "stepper" => html.push_str(&format!(
            "<label class=\"item\"><span class=\"grow\">{}</span><input type=\"number\" name=\"{name}\" value=\"{}\" min=\"{}\" max=\"{}\" step=\"{}\" style=\"width:5em\"></label>",
            text("label"),
            number("value"),
            number("min"),
            number("max"),
            node.get("step").and_then(Value::as_f64).map_or_else(|| "1".to_owned(), |step| step.to_string())
        )),
        "date" => {
            let kind = match node.get("mode").and_then(Value::as_str) {
                Some("time") => "time",
                Some("datetime") => "datetime-local",
                _ => "date",
            };
            html.push_str(&format!(
                "<label class=\"field\">{}<input type=\"{kind}\" name=\"{name}\" value=\"{value}\" min=\"{}\" max=\"{}\">{error}</label>",
                text("label"),
                text("min"),
                text("max")
            ));
        }
        "chips" => {
            let single = node.get("single").and_then(Value::as_bool) == Some(true);
            let on: Vec<String> = node
                .get("value")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(escape)
                .collect();
            html.push_str("<div class=\"chips\">");
            for (choice, label, _) in choices(node) {
                let kind = if single { "radio" } else { "checkbox" };
                html.push_str(&format!(
                    "<label class=\"chip\"><input type=\"{kind}\" name=\"{name}\" value=\"{choice}\"{}>{label}</label>",
                    checked(on.contains(&choice))
                ));
            }
            html.push_str("</div>");
        }
        "progress" => {
            let bar = node
                .get("value")
                .and_then(Value::as_f64)
                .map_or_else(|| "<progress></progress>".to_owned(), |value| format!("<progress value=\"{value}\" max=\"1\"></progress>"));
            html.push_str(&format!("<label class=\"field\">{}{bar}</label>", text("label")));
        }
        "disclosure" => {
            let open = if node.get("open").and_then(Value::as_bool) == Some(true) { " open" } else { "" };
            let subtitle = text("subtitle");
            let subtitle = if subtitle.is_empty() { String::new() } else { format!(" <small>{subtitle}</small>") };
            html.push_str(&format!("<details{open}><summary>{}{subtitle}</summary>", text("title")));
            nodes(node.get("children"), html);
            html.push_str("</details>");
        }
        // Each tab, its pane under its label: the phone shows one at a time...
        "tabs" => {
            let tabs = node.get("tabs").and_then(Value::as_array).cloned().unwrap_or_default();
            for (index, tab) in tabs.iter().enumerate() {
                let label = tab.get("label").and_then(Value::as_str).map(escape).unwrap_or_default();
                let showing = tab.get("value").and_then(Value::as_str).map(escape).unwrap_or_default();
                let open = if showing == value || (value.is_empty() && index == 0) { " open" } else { "" };
                html.push_str(&format!("<details{open}><summary>{label}</summary>"));
                nodes(tab.get("children"), html);
                html.push_str("</details>");
            }
        }
        "pager" => {
            html.push_str("<div class=\"pager\">");
            for page in node.get("pages").and_then(Value::as_array).into_iter().flatten() {
                html.push_str("<div class=\"page\">");
                preview(page, html);
                html.push_str("</div>");
            }
            html.push_str("</div>");
        }
        "menu" => {
            let label = text("label");
            html.push_str(&format!(
                "<details class=\"menu\"><summary class=\"button tonal\">{}</summary>",
                if label.is_empty() { "…".to_owned() } else { label }
            ));
            menu_items(node.get("items"), html);
            html.push_str("</details>");
        }
        _ => {}
    }
}

/// A menu's actions, or an item's, as buttons.
fn menu_items(items: Option<&Value>, html: &mut String) {
    for item in items.and_then(Value::as_array).into_iter().flatten() {
        let label = item.get("label").and_then(Value::as_str).map(escape).unwrap_or_default();
        let tone = safe_token(item.get("tone"));
        html.push_str(&control(item.get("on"), &label, &format!("tool {tone}")));
    }
}

/// A text's Markdown, within a line, as HTML: `**bold**`, `*italic*` (or `_italic_`), `` `code` ``
/// and `[links](url)`, as the phones read it; anything else as it's written.
fn markdown(source: &str) -> String {
    let mut html = String::new();
    let mut rest = source;
    let mut open: Vec<&str> = Vec::new();
    while let Some(character) = rest.chars().next() {
        // A link: its text, then where it goes...
        if character == '['
            && let Some((label, after)) = rest[1..].split_once("](")
            && let Some((url, after)) = after.split_once(')')
            && !label.contains('[')
        {
            if let Some(href) = safe_url(url) {
                html.push_str(&format!("<a href=\"{}\">{}</a>", escape(href), markdown(label)));
            } else {
                html.push_str(&markdown(label));
            }
            rest = after;
            continue;
        }
        if character == '`'
            && let Some((code, after)) = rest[1..].split_once('`')
        {
            html.push_str(&format!("<code>{}</code>", escape(code)));
            rest = after;
            continue;
        }
        let (mark, tag) = if rest.starts_with("**") {
            ("**", "strong")
        } else if character == '*' || character == '_' {
            (&rest[..1], "em")
        } else {
            ("", "")
        };
        if !mark.is_empty() {
            // ...and bold and italic, where they open and close.
            if open.last() == Some(&mark) {
                open.pop();
                html.push_str(&format!("</{tag}>"));
            } else if rest[mark.len()..].contains(mark) {
                open.push(mark);
                html.push_str(&format!("<{tag}>"));
            } else {
                html.push_str(&escape(mark));
            }
            rest = &rest[mark.len()..];
            continue;
        }
        html.push_str(&escape(&character.to_string()));
        rest = &rest[character.len_utf8()..];
    }
    html
}

/// `inner`, as a link or a button that does what `action` says, in a browser.
fn control(action: Option<&Value>, inner: &str, class: &str) -> String {
    let class = escape(class);
    let url = |action: &Value| action.get("url").and_then(Value::as_str).and_then(safe_url).map(escape);
    match action {
        Some(action) if action.get("type").and_then(Value::as_str) == Some("visit") => match url(action) {
            Some(href) => format!("<a class=\"{class}\" href=\"{href}\">{inner}</a>"),
            None => format!("<div class=\"{class}\">{inner}</div>"),
        },
        Some(action) if action.get("type").and_then(Value::as_str) == Some("open") => match url(action) {
            Some(href) => {
                format!("<a class=\"{class}\" href=\"{href}\" target=\"_blank\" rel=\"noopener\">{inner}</a>")
            }
            None => format!("<div class=\"{class}\">{inner}</div>"),
        },
        Some(action) if action.get("type").and_then(Value::as_str) == Some("submit") => match url(action) {
            Some(target) => {
                let method =
                    action.get("method").and_then(Value::as_str).map(escape).unwrap_or_else(|| "POST".to_owned());
                format!(
                    "<button class=\"{class}\" formaction=\"{target}\" name=\"_method\" value=\"{method}\">{inner}</button>"
                )
            }
            None => format!("<div class=\"{class}\">{inner}</div>"),
        },
        _ => format!("<div class=\"{class}\">{inner}</div>"),
    }
}

/// `url`, when a browser may safely follow it: a path on this site (not protocol-relative or
/// containing backslashes), or an `http:`, `https:` or `mailto:` URL. Refuses `javascript:`,
/// `data:`, `vbscript:`, etc.
fn safe_url(url: &str) -> Option<&str> {
    let url = url.trim();
    if url.is_empty() || url.bytes().any(|byte| byte.is_ascii_control()) {
        return None;
    }
    if url.starts_with('/') {
        return (!url.starts_with("//") && !url.starts_with("/\\") && !url.contains('\\')).then_some(url);
    }
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")).then_some(url)
}

/// A single CSS class token from a screen's JSON (`style`, `tone`): plain ASCII letters, digits,
/// `-` and `_`, or empty if it contains anything else.
fn safe_token(value: Option<&Value>) -> &str {
    value
        .and_then(Value::as_str)
        .filter(|token| token.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')))
        .unwrap_or("")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn is_color(text: &str) -> bool {
    text.len() <= 9 && text.starts_with('#') && text[1..].chars().all(|character| character.is_ascii_hexdigit())
}

/// A request a native screen made, for the dev console.
#[cfg_attr(not(feature = "dev"), allow(dead_code))]
pub(crate) struct Fetched {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) status: u16,
    pub(crate) started: Instant,
    pub(crate) location: Option<String>,
    /// Laravel refused it for its CSRF token ([`is_token_mismatch`]).
    pub(crate) csrf: bool,
}

/// The phone's languages, `de-DE,en-US`, as `Accept-Language` says them: `de-DE, en-US;q=0.9`.
/// Nothing that isn't a language tag goes in.
fn accept_language(languages: &str) -> Option<String> {
    let tags: Vec<&str> = languages
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty() && tag.len() <= 35 && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .take(6)
        .collect();
    let mut said = String::new();
    for (at, tag) in tags.iter().enumerate() {
        if at > 0 {
            said.push_str(&format!(", {tag};q=0.{}", 10 - at));
        } else {
            said.push_str(tag);
        }
    }
    (!said.is_empty()).then_some(said)
}

/// Do what a tap on a native screen asks, the payload of [`laranative::view::ACTION`]: `screen`,
/// the screen's id on the phone; `url`, its path; `action`, the tap's [`laranative::view::Action`];
/// `values`, its fields' and switches' values; and `languages`, the phone's, which the app gets as
/// `Accept-Language`. The answer goes to the phone; `record` hears
/// about the request.
pub(crate) async fn act(browser: &Browser, phone: &dyn Bridge, payload: Value, record: &(dyn Fn(Fetched) + Sync)) {
    let request_id = payload["request"].as_u64();
    let screen = payload.get("screen").cloned().unwrap_or(Value::Null);
    let from = payload.get("url").and_then(Value::as_str).unwrap_or("/").to_owned();
    let action = payload.get("action").cloned().unwrap_or(Value::Null);
    let kind = action.get("type").and_then(Value::as_str).unwrap_or("");
    let target = action.get("url").and_then(Value::as_str).unwrap_or("");

    let (method, target, body, navigation) = match kind {
        "visit" => (
            Method::GET,
            target.to_owned(),
            None,
            if action.get("replace").and_then(Value::as_bool) == Some(true) { "replace" } else { "push" },
        ),
        "submit" => {
            let method = action
                .get("method")
                .and_then(Value::as_str)
                .and_then(|method| method.parse().ok())
                .unwrap_or(Method::POST);
            let values = payload.get("values").cloned().unwrap_or_else(|| Value::Object(Map::new()));
            let navigation = if action["push"] == true {
                "push"
            } else if action["replace"] == true {
                "replace"
            } else {
                "return"
            };
            (method, target.to_owned(), Some(values), navigation)
        }
        "reload" => (Method::GET, from.clone(), None, "refresh"),
        // The screen again, with what's typed in its search field in its query string...
        "search" => {
            let name = action.get("name").and_then(Value::as_str).unwrap_or("q");
            let value = action.get("value").and_then(Value::as_str).unwrap_or("");
            (Method::GET, with_query(&from, name, value), None, "refresh")
        }
        // ...or a section's next rows, which the phone adds to it.
        "more" => (Method::GET, target.to_owned(), None, "more"),
        _ => {
            tracing::warn!(%kind, "a native screen asked for something the bridge doesn't do");
            reply(phone, request_id, "View.Idle", json!({ "screen": screen })).await;
            return;
        }
    };

    // A website opens in the phone's browser...
    let Some(path) = resolve(browser, &target, &from) else {
        reply(phone, request_id, "View.Web", json!({ "screen": screen, "url": target })).await;
        return;
    };

    let origin = browser.origin().to_owned();
    let mut request = Request::builder()
        .method(method.clone())
        .uri(path.as_str())
        .header(ACCEPT, SCREEN_ACCEPT)
        .header(SCREEN_REQUEST_HEADER, "1")
        .header(ORIGIN, origin.as_str())
        .header(REFERER, format!("{origin}{from}"));
    // The phone's languages, as a browser says them, so the app's locale middleware has them...
    if let Some(languages) = payload.get("languages").and_then(Value::as_str).and_then(accept_language) {
        request = request.header(http::header::ACCEPT_LANGUAGE, languages);
    }
    let body = match body {
        Some(values) => {
            request = request.header(CONTENT_TYPE, "application/json");
            Bytes::from(serde_json::to_vec(&values).unwrap_or_default())
        }
        None => Bytes::new(),
    };
    let Ok(request) = request.body(body) else {
        let message = format!("`{target}` isn't a URL the app can go to");
        failed(phone, request_id, screen, StatusCode::BAD_REQUEST, Some(message), &from).await;
        return;
    };

    let started = Instant::now();
    let response = browser.handle(request).await;
    let status = response.status();
    let location = response
        .headers()
        .get(LOCATION_HEADER)
        .and_then(|value| value.to_str().ok())
        .map_or_else(|| path.clone(), str::to_owned);
    let redirected = response.headers().contains_key(REDIRECTED_HEADER);
    let csrf = is_token_mismatch(response.headers());
    record(Fetched {
        method: method.to_string(),
        path: path.clone(),
        status: status.as_u16(),
        started,
        location: redirected.then(|| location.clone()),
        csrf,
    });

    if is_screen(&response) {
        let Ok(shown) = serde_json::from_slice::<Value>(response.body()) else {
            let message = "The app returned an invalid screen.".to_owned();
            failed(phone, request_id, screen, StatusCode::INTERNAL_SERVER_ERROR, Some(message), &path).await;
            return;
        };
        let navigation = if navigation == "refresh" && redirected { "push" } else { navigation };
        tracing::debug!(%method, %location, navigation, "rendering a native screen");
        let mut result = json!({ "screen": shown, "url": location, "navigation": navigation, "from": screen });
        if redirected && action["refresh_parent"] == true {
            result["refresh_parent"] = Value::Bool(true);
        }
        if kind == "more" {
            result["section"] = action.get("section").cloned().unwrap_or(Value::Null);
        }
        reply(phone, request_id, "View.Show", result).await;
        return;
    }

    let json = serde_json::from_slice::<Value>(response.body()).ok();
    let message = json.as_ref().and_then(|json| json.get("message")).and_then(Value::as_str).map(str::to_owned);

    if status == StatusCode::UNPROCESSABLE_ENTITY {
        // Each field's first message...
        let errors: Map<String, Value> = json
            .as_ref()
            .and_then(|json| json.get("errors"))
            .and_then(Value::as_object)
            .map(|errors| {
                errors
                    .iter()
                    .map(|(field, messages)| {
                        let first = messages
                            .as_array()
                            .and_then(|messages| messages.first())
                            .or(Some(messages))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        (field.clone(), Value::String(first.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        reply(phone, request_id, "View.Errors", json!({ "screen": screen, "message": message, "errors": errors }))
            .await;
        return;
    }

    // A page, which the webview shows: one the tap went to, or a form's redirect led to...
    let landed_on_get = method == Method::GET || redirected;
    if status.is_success() && content_type(&response).starts_with("text/html") && landed_on_get {
        // The webview gets the page as it was fetched, with what it showed once...
        browser.keep(&location, response);
        reply(phone, request_id, "View.Web", json!({ "screen": screen, "url": format!("{origin}{location}") })).await;
        return;
    }
    // ...or the sign-in page, which the web's own flow gets to...
    if status == StatusCode::UNAUTHORIZED && method == Method::GET {
        reply(phone, request_id, "View.Web", json!({ "screen": screen, "url": format!("{origin}{location}") })).await;
        return;
    }
    // ...or a redirect elsewhere, such as to a website.
    if status.is_redirection()
        && let Some(elsewhere) = response.headers().get(http::header::LOCATION).and_then(|value| value.to_str().ok())
    {
        reply(phone, request_id, "View.Web", json!({ "screen": screen, "url": elsewhere })).await;
        return;
    }
    if status.is_success() {
        reply(phone, request_id, "View.Idle", json!({ "screen": screen })).await;
        return;
    }

    // A session that expired is the phones' "The page expired", not "That isn't allowed"...
    let status = if csrf { StatusCode::from_u16(EXPIRED).unwrap_or(status) } else { status };
    failed(phone, request_id, screen, status, message.filter(|message| !message.is_empty()), &path).await;
}

/// Tell the phone a request failed: with the app's `message`, or without one, so the phone says it
/// in its own language from the `status` ("That isn't allowed.", for a 403). One from no screen,
/// such as the app's first, comes with its `url`, for the phone's screen that offers to try again.
async fn failed(
    phone: &dyn Bridge,
    request_id: Option<u64>,
    screen: Value,
    status: StatusCode,
    message: Option<String>,
    path: &str,
) {
    let mut failure = json!({ "screen": screen, "status": status.as_u16() });
    if let Some(message) = message {
        failure["message"] = Value::String(message);
    }
    if failure["screen"].is_null() {
        failure["url"] = Value::String(path.to_owned());
    }
    reply(phone, request_id, "View.Failed", failure).await;
}

async fn reply(phone: &dyn Bridge, request_id: Option<u64>, function: &str, mut parameters: Value) {
    if let Some(id) = request_id {
        parameters["request"] = json!(id);
    }
    tell(phone, function, parameters).await;
}

/// `path` with `name` set to `value` in its query string, or taken out of it for an empty one: a
/// screen's search, which keeps the rest of its query.
fn with_query(path: &str, name: &str, value: &str) -> String {
    let (base, query) = path.split_once('?').unwrap_or((path, ""));
    let encode = |text: &str| {
        text.bytes()
            .map(|byte| match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
                _ => format!("%{byte:02X}"),
            })
            .collect::<String>()
    };
    let encoded = encode(name);
    let mut pairs: Vec<String> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        // A search starts again from its first page...
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("");
            key != name && key != encoded && key != "page"
        })
        .map(str::to_owned)
        .collect();
    if !value.is_empty() {
        pairs.push(format!("{encoded}={}", encode(value)));
    }
    if pairs.is_empty() { base.to_owned() } else { format!("{base}?{}", pairs.join("&")) }
}

/// `target`, relative to the screen at `from`, as the app's path; `None` when it's a website.
fn resolve(browser: &Browser, target: &str, from: &str) -> Option<String> {
    if target.is_empty() {
        return Some(from.to_owned());
    }
    if let Some(query) = target.strip_prefix('?') {
        let base = from.split('?').next().unwrap_or("/");
        return Some(format!("{base}?{query}"));
    }
    if target.starts_with("http://")
        || target.starts_with("https://")
        || target.starts_with("//")
        || target.starts_with("/\\")
    {
        return browser.app_path(target);
    }
    if target.starts_with('/') {
        return Some(target.to_owned());
    }
    // Relative to the screen's own path, as a link's would be...
    let base = from.split('?').next().unwrap_or("/");
    let directory = base.rsplit_once('/').map_or("", |(directory, _)| directory);
    Some(format!("{directory}/{target}"))
}

/// Tell the phone, which is waiting on the tap.
async fn tell(phone: &dyn Bridge, function: &str, parameters: Value) {
    if let Err(error) = phone.call(function, parameters).await {
        tracing::error!(function, %error, "couldn't tell the phone what a tap on a native screen led to");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    #[test]
    fn the_phones_languages_are_said_as_a_browser_says_them() {
        use super::accept_language;
        assert_eq!(accept_language("de-DE,en-US").as_deref(), Some("de-DE, en-US;q=0.9"));
        assert_eq!(accept_language("ja").as_deref(), Some("ja"));
        assert_eq!(
            accept_language("ar,fr-FR,en,pt-BR,es,it,nl").as_deref(),
            Some("ar, fr-FR;q=0.9, en;q=0.8, pt-BR;q=0.7, es;q=0.6, it;q=0.5")
        );
        assert_eq!(accept_language("en\r\nX-Evil: 1"), None, "nothing but language tags");
        assert_eq!(accept_language(""), None);
    }

    use axum::response::IntoResponse;
    use axum::routing::get;
    use laranative::view::{Screen, image, item, visit};

    use super::*;
    use crate::backend::{Backend, BoxFuture, ListenerError};
    use crate::cookies::CookieJar;

    /// What the app told the phone.
    static TOLD: Mutex<Vec<(String, Value)>> = Mutex::new(Vec::new());

    struct Phone;

    impl laranative::Bridge for Phone {
        fn call(&self, function: &str, parameters: Value) -> laranative::Call {
            TOLD.lock().unwrap().push((function.to_owned(), parameters));
            Box::pin(async { Ok(Value::Null) })
        }
    }

    /// How many times the app made the map page.
    static MAPS: AtomicUsize = AtomicUsize::new(0);

    /// An application that's just a router.
    struct Routed(axum::Router);

    impl Backend for Routed {
        fn handle(&self, request: Request<Bytes>) -> BoxFuture<'_, Response<Bytes>> {
            use http_body_util::BodyExt;
            use tower::ServiceExt;

            Box::pin(async move {
                let Ok(response) = self.0.clone().oneshot(request.map(axum::body::Body::from)).await;
                let (parts, body) = response.into_parts();
                Response::from_parts(parts, body.collect().await.unwrap().to_bytes())
            })
        }

        fn dispatch_event(&self, _: String, _: Value) -> BoxFuture<'_, Result<(), ListenerError>> {
            Box::pin(async { Ok(()) })
        }

        fn connect(&self, _: Arc<dyn Bridge>) {}
    }

    fn told() -> (String, Value) {
        TOLD.lock().unwrap().pop().expect("the phone was told nothing")
    }

    fn screen(screen: Screen) -> axum::response::Response {
        ([(CONTENT_TYPE, SCREEN_TYPE)], screen.to_json().to_string()).into_response()
    }

    fn browser() -> Browser {
        let router = axum::Router::new()
            .route("/places", get(|| async { screen(Screen::new("Places").child(item("Falls").image(image("/thumb.png")).on(visit("/places/1")))) }).post(
                |body: axum::body::Bytes| async move {
                    let values: Value = serde_json::from_slice(&body).unwrap_or_default();
                    if values["name"].as_str().unwrap_or("").is_empty() {
                        let errors = json!({ "message": "The name is missing.", "errors": { "name": ["The name field is required."] } });
                        return (StatusCode::UNPROCESSABLE_ENTITY, axum::Json(errors)).into_response();
                    }
                    (StatusCode::SEE_OTHER, [(http::header::LOCATION, "/places/1")]).into_response()
                },
            ))
            .route("/places/1", get(|| async { screen(Screen::new("Falls")) }))
            // Laravel's answer to a CSRF token that didn't match, and a policy's refusal...
            .route(
                "/expired",
                axum::routing::post(|| async {
                    let message = axum::Json(json!({ "message": "CSRF token mismatch." }));
                    (StatusCode::FORBIDDEN, [("x-csrf-error", "token-mismatch")], message).into_response()
                }),
            )
            .route("/refused", axum::routing::post(|| async { StatusCode::FORBIDDEN }))
            .route("/found", get(|uri: http::Uri| async move { screen(Screen::new(uri.query().unwrap_or(""))) }))
            .route("/map", axum::routing::put(|| async { (StatusCode::FOUND, [(http::header::LOCATION, "/map")]) }))
            .route("/thumb.png", get(|| async { ([(CONTENT_TYPE, "image/png")], vec![137_u8, 80, 78, 71]) }))
            .route(
                "/map",
                get(|| async { axum::response::Html(format!("<p>Map {}</p>", MAPS.fetch_add(1, Ordering::SeqCst) + 1)) }),
            );
        // (`/map` takes both: the PUT above, the GET here.)
        Browser::new(
            Arc::new(Routed(router)),
            "http://laravel.localhost".to_owned(),
            http::HeaderValue::from_static("laravel.localhost"),
            CookieJar::default(),
        )
    }

    fn tap(action: Value, values: Value) -> Value {
        json!({ "screen": "s1", "url": "/places", "action": action, "values": values })
    }

    #[tokio::test]
    async fn taps_on_a_screen_go_to_the_app_and_its_answer_to_the_phone() {
        let browser = browser();

        // A page load gets the screen to draw, its images with it...
        let page =
            browser.handle(Request::get("/places").header(ACCEPT, "text/html").body(Bytes::new()).unwrap()).await;
        let html = String::from_utf8_lossy(page.body()).into_owned();
        assert!(html.contains(r#"<script id="laranative-screen" type="application/json">{"screen":{"#), "{html}");
        assert!(html.contains("data:image/png;base64,iVBORw=="), "{html}");

        act(&browser, &Phone, tap(json!({ "type": "visit", "url": "/places/1" }), json!({})), &|_| {}).await;
        let (function, shown) = told();
        assert_eq!(
            (function.as_str(), &shown["url"], &shown["navigation"], &shown["screen"]["title"]),
            ("View.Show", &json!("/places/1"), &json!("push"), &json!("Falls"))
        );

        act(&browser, &Phone, tap(json!({ "type": "submit", "url": "/places" }), json!({ "name": "" })), &|_| {}).await;
        assert_eq!(
            told(),
            (
                "View.Errors".to_owned(),
                json!({ "screen": "s1", "message": "The name is missing.", "errors": { "name": "The name field is required." } })
            )
        );

        // A form that saves redirects to where it leads, which the bridge follows...
        let fetched = Mutex::new(None);
        let mut save =
            tap(json!({ "type": "submit", "url": "/places", "refresh_parent": true }), json!({ "name": "Falls" }));
        save["request"] = json!(7);
        act(&browser, &Phone, save, &|request| {
            *fetched.lock().unwrap() = Some((request.method, request.path, request.status, request.location));
        })
        .await;
        let (function, shown) = told();
        assert_eq!(
            (function.as_str(), &shown["url"], &shown["navigation"]),
            ("View.Show", &json!("/places/1"), &json!("return"))
        );
        assert_eq!(shown["request"], 7);
        assert_eq!(shown["refresh_parent"], true);
        assert_eq!(
            fetched.into_inner().unwrap(),
            Some(("POST".to_owned(), "/places".to_owned(), 200, Some("/places/1".to_owned())))
        );

        act(&browser, &Phone, tap(json!({ "type": "visit", "url": "/map" }), json!({})), &|_| {}).await;
        assert_eq!(told(), ("View.Web".to_owned(), json!({ "screen": "s1", "url": "http://laravel.localhost/map" })));

        // A form that redirects to its own address, a page, leads there too...
        act(&browser, &Phone, tap(json!({ "type": "submit", "url": "/map", "method": "PUT" }), json!({})), &|_| {})
            .await;
        assert_eq!(told(), ("View.Web".to_owned(), json!({ "screen": "s1", "url": "http://laravel.localhost/map" })));

        // ...and the webview shows the page the bridge fetched there, with anything it showed once,
        // such as a "Saved" message; loading it again fetches it again.
        let load = || browser.handle(Request::get("/map").header(ACCEPT, "text/html").body(Bytes::new()).unwrap());
        assert_eq!(load().await.body(), "<p>Map 2</p>");
        assert_eq!(load().await.body(), "<p>Map 3</p>");

        act(&browser, &Phone, tap(json!({ "type": "visit", "url": "https://example.com/" }), json!({})), &|_| {}).await;
        assert_eq!(told(), ("View.Web".to_owned(), json!({ "screen": "s1", "url": "https://example.com/" })));

        // A failure the app says nothing about goes with its status alone, for the phone's own words
        // for it, in its language...
        act(&browser, &Phone, tap(json!({ "type": "visit", "url": "/gone" }), json!({})), &|_| {}).await;
        assert_eq!(told(), ("View.Failed".to_owned(), json!({ "screen": "s1", "status": 404 })));
        // ...and one from no screen, such as the app's first, with where to try again.
        act(&browser, &Phone, json!({ "url": "/", "action": { "type": "visit", "url": "/gone" } }), &|_| {}).await;
        assert_eq!(told(), ("View.Failed".to_owned(), json!({ "screen": null, "status": 404, "url": "/gone" })));

        // A session that expired is the phones' 419, "The page expired", which tells it from a
        // policy's 403, "That isn't allowed"...
        let csrf = Mutex::new(None);
        act(&browser, &Phone, tap(json!({ "type": "submit", "url": "/expired" }), json!({})), &|request| {
            *csrf.lock().unwrap() = Some((request.status, request.csrf));
        })
        .await;
        assert_eq!(
            told(),
            ("View.Failed".to_owned(), json!({ "screen": "s1", "status": 419, "message": "CSRF token mismatch." }))
        );
        assert_eq!(csrf.into_inner().unwrap(), Some((403, true)), "the dev console hears Laravel's 403");
        act(&browser, &Phone, tap(json!({ "type": "submit", "url": "/refused" }), json!({})), &|_| {}).await;
        assert_eq!(told(), ("View.Failed".to_owned(), json!({ "screen": "s1", "status": 403 })));

        // A search loads the screen again, with what's typed in its query string...
        let search = json!({ "type": "search", "name": "q", "value": "the falls" });
        act(
            &browser,
            &Phone,
            json!({ "screen": "s1", "url": "/found?sort=new", "action": search, "values": {} }),
            &|_| {},
        )
        .await;
        let (function, shown) = told();
        assert_eq!(
            (function.as_str(), &shown["url"], &shown["navigation"], &shown["screen"]["title"]),
            ("View.Show", &json!("/found?sort=new&q=the%20falls"), &json!("refresh"), &json!("sort=new&q=the%20falls"))
        );
        // ...and a section's next rows come, for the phone to add to it.
        let more = json!({ "type": "more", "url": "/found?page=2", "section": "recent" });
        act(&browser, &Phone, json!({ "screen": "s1", "url": "/found", "action": more, "values": {} }), &|_| {}).await;
        let (function, shown) = told();
        assert_eq!(
            (function.as_str(), &shown["navigation"], &shown["section"], &shown["screen"]["title"]),
            ("View.Show", &json!("more"), &json!("recent"), &json!("page=2"))
        );
    }

    #[test]
    fn a_screen_shows_in_a_browser_as_a_page() {
        let screen = laranative::view::Screen::new("Places <3>")
            .dark()
            .child(
                laranative::view::section(
                    [laranative::view::item("Falls").on(laranative::view::visit("/waypoints/1"))],
                )
                .title("Near"),
            )
            .to_json();

        let page = host_page(&screen, "/", true);
        let html = String::from_utf8_lossy(page.body());
        assert!(html.contains(r#"<meta name="color-scheme" content="dark">"#), "{html}");
        assert!(html.contains("<title>Places &lt;3&gt;</title>"), "{html}");
        assert!(
            html.contains(
                r#"<a class="item" href="/waypoints/1"><span class="grow ">Falls</span><small>›</small></a>"#
            ),
            "{html}"
        );
        // The screen itself, for the phone, can't end its script early...
        assert!(html.contains("\"title\":\"Places \\u003c3>\""), "{html}");

        // A phone's own app gets the screen alone: nothing for its webview to show before it...
        let page = host_page(&screen, "/", false);
        let html = String::from_utf8_lossy(page.body());
        assert!(html.contains("\"title\":\"Places \\u003c3>\""), "{html}");
        assert!(!html.contains(r#"class="item""#), "{html}");
    }

    #[test]
    fn markdown_reads_as_the_phones_read_it() {
        assert_eq!(
            markdown("Read the **terms** and [the *guide*](/guide), or `a<b`."),
            r#"Read the <strong>terms</strong> and <a href="/guide">the <em>guide</em></a>, or <code>a&lt;b</code>."#
        );
        assert_eq!(markdown("2 * 3 = 6, [not a link"), "2 * 3 = 6, [not a link");
        assert_eq!(markdown("_so_ café"), "<em>so</em> café");
    }

    #[test]
    fn a_search_keeps_the_rest_of_the_query_and_starts_from_the_first_page() {
        assert_eq!(with_query("/quests", "q", "falls"), "/quests?q=falls");
        assert_eq!(
            with_query("/quests?sort=new&q=old&page=3", "q", "the falls & co"),
            "/quests?sort=new&q=the%20falls%20%26%20co"
        );
        assert_eq!(with_query("/quests?q=old", "q", ""), "/quests");
        assert_eq!(with_query("/quests?sort=new&q=old", "q", ""), "/quests?sort=new");
        assert_eq!(with_query("/", "q", "café"), "/?q=caf%C3%A9");
    }

    #[test]
    fn a_tab_bar_shows_in_a_browser_with_the_screens_tab_showing() {
        use laranative::view::{Screen, tab_item};

        let tabs = [
            tab_item("map", "Quests", "/"),
            tab_item("star", "Leaderboard", "/leaderboard").badge("2"),
            tab_item("settings", "Settings", "/settings/"),
        ];
        let screen = Screen::new("Falls").tab_bar(tabs.clone()).to_json();
        let html =
            String::from_utf8_lossy(&host_page(&screen, "/leaderboard/today?week=2", true).into_body()).into_owned();
        assert!(html.contains(r#"<a href="/leaderboard" aria-current="page">Leaderboard <b>2</b></a>"#), "{html}");
        assert!(html.contains(r#"<a href="/">Quests</a>"#), "{html}");

        let tabs = screen["tab_bar"].as_array().cloned().unwrap_or_default();
        assert_eq!(showing_tab(&tabs, "/"), Some(0));
        assert_eq!(showing_tab(&tabs, "/quests/3"), None, "a path under no tab but the first's own");
        assert_eq!(showing_tab(&tabs, "/settings"), Some(2));
        assert_eq!(showing_tab(&tabs, "/settingsx"), None);

        let marked =
            Screen::new("Falls").tab_bar([tab_item("map", "Quests", "/"), tab_item("star", "Top", "/top").selected()]);
        let tabs = marked.to_json()["tab_bar"].as_array().cloned().unwrap_or_default();
        assert_eq!(showing_tab(&tabs, "/"), Some(1));

        // ...and none for the phone's own app, which draws its own.
        let html = String::from_utf8_lossy(&host_page(&screen, "/", false).into_body()).into_owned();
        assert!(!html.contains("class=\"tabbar\""), "{html}");
    }

    #[test]
    fn browser_preview_blocks_unsafe_urls_and_class_injection() {
        // Unsafe URL schemes and protocol-relative links are refused in markdown, actions, tabs and section.more...
        assert_eq!(markdown("Click [here](javascript:alert)"), "Click here");
        assert!(!markdown("Click [here](javascript:alert(1))").contains("<a"));
        assert_eq!(markdown("Click [here](  JaVaScRiPt:alert)"), "Click here");
        assert!(!markdown("Click [here](data:text/html,<script>alert(1)</script>)").contains("<a"));
        assert_eq!(markdown("Click [here](vbscript:msgbox)"), "Click here");
        assert_eq!(markdown("Click [here](//evil.example/x)"), "Click here");
        assert_eq!(markdown("Click [here](/\\evil.example/x)"), "Click here");
        assert_eq!(
            markdown("Read [docs](https://example.com) or [mail](mailto:hi@example.com)"),
            r#"Read <a href="https://example.com">docs</a> or <a href="mailto:hi@example.com">mail</a>"#
        );

        let screen = json!({
            "title": "Test",
            "tab_bar": [
                { "label": "Bad", "url": "javascript:alert(1)" },
                { "label": "Good", "url": "/good" },
            ],
            "body": [
                { "type": "text", "text": "Hi", "style": "title\" onclick=\"alert(1)", "tone": "danger\" onmouseover=\"x" },
                { "type": "clock", "since": 0, "style": "x\" onload=\"1", "tone": "y\" onfocus=\"1" },
                { "type": "badge", "text": "New", "tone": "accent\" onclick=\"1" },
                {
                    "type": "section",
                    "more": "javascript:alert(1)",
                    "children": [
                        {
                            "type": "item",
                            "title": "Row",
                            "tone": "muted\" onclick=\"1",
                            "on": { "type": "visit", "url": "javascript:alert(1)" },
                            "menu": [{ "label": "Run", "tone": "danger\" onclick=\"1", "on": { "type": "submit", "url": "javascript:alert(1)" } }],
                        },
                        {
                            "type": "button",
                            "label": "Go",
                            "style": "tonal\" onclick=\"1",
                            "tone": "danger\" onclick=\"1",
                            "on": { "type": "open", "url": "data:text/html,evil" },
                        },
                    ],
                },
            ],
        });
        let html = String::from_utf8_lossy(&host_page(&screen, "/", true).into_body()).into_owned();
        let (_, body) = html.split_once("<body>").unwrap();
        assert!(!body.contains("javascript:"), "{body}");
        assert!(!body.contains("data:text/html"), "{body}");
        assert!(!body.contains("onclick="), "{body}");
        assert!(!body.contains("onmouseover="), "{body}");
        assert!(!body.contains("onload="), "{body}");
        assert!(!body.contains("onfocus="), "{body}");
        assert!(body.contains(r#"<a href="/good">Good</a>"#), "{body}");
    }
}
