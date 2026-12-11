// LaraNative Dev's inspector: what the app on the laptop is doing, over the page on the phone.
// It lives in a shadow root, so the app's styles and the inspector's can't touch each other.
(() => {
    if (window.__laranative) return;

    const KEEP = 300;
    const entries = [];
    let tab = 'request';
    let open = false;
    let expanded = null;
    let connected = true;

    const host = document.createElement('div');
    host.id = 'laranative-inspector';
    host.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:2147483646';
    const root = host.attachShadow({ mode: 'open' });
    root.innerHTML = `
<style>
  * { box-sizing: border-box; font-family: ui-sans-serif, system-ui, sans-serif; }
  /* The display rules below would otherwise beat the hidden attribute... */
  [hidden] { display: none !important; }
  .bubble { pointer-events: auto; position: absolute; right: 14px; bottom: calc(env(safe-area-inset-bottom) + 18px);
    width: 50px; height: 50px; border-radius: 16px; border: 0; padding: 0; color: #fff; display: grid; place-items: center;
    background: #f53003;
    box-shadow: 0 0 0 2px #3fb950, 0 8px 22px rgba(0,0,0,.4); touch-action: none; user-select: none; -webkit-user-select: none;
    transition: left .2s ease, top .2s ease, opacity .2s, box-shadow .3s; }
  .bubble.dragging { transition: none; opacity: .85; }
  .bubble.off { box-shadow: 0 0 0 2px #ff6b5b, 0 8px 22px rgba(0,0,0,.4); animation: pulse 1.4s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: .55; } }
  @media (prefers-reduced-motion: reduce) { .bubble.off { animation: none; } }
  .bubble i { position: absolute; top: -6px; right: -6px; min-width: 20px; height: 20px; border-radius: 10px; background: #111110;
    font: 700 11px system-ui; font-style: normal; display: grid; place-items: center; padding: 0 5px; box-shadow: 0 0 0 2px #f53003; }
  .sheet { pointer-events: auto; position: absolute; left: 0; right: 0; bottom: 0; height: 70vh; background: #151514; color: #ededec;
    border-radius: 20px 20px 0 0; display: flex; flex-direction: column; box-shadow: 0 -10px 30px rgba(0,0,0,.5);
    border-top: 1px solid rgba(255,255,255,.08); transition: transform .2s ease, height .2s ease; }
  .sheet.dragging { transition: none; }
  .sheet.tall { height: calc(100vh - env(safe-area-inset-top) - 12px); }
  .grip { touch-action: none; padding: 8px 0 2px; display: grid; place-items: center; }
  .grip span { width: 40px; height: 5px; border-radius: 3px; background: #3a3a35; }
  .head { touch-action: none; display: flex; align-items: center; gap: 8px; padding: 6px 14px 12px; border-bottom: 1px solid rgba(255,255,255,.07); font: 600 15px system-ui; }
  .head b { color: #f53003; font-weight: 800; } .head .brand { font-weight: 800; letter-spacing: -.02em; } .head .grow { flex: 1; }
  .head .t { font-weight: 400; font-size: 13px; }
  .head button, .tabs button { background: #26261f; color: #ededec; border: 0; border-radius: 10px; padding: 7px 12px; font: 600 13px system-ui; }
  .tabs { display: flex; gap: 6px; padding: 10px 14px; border-bottom: 1px solid rgba(255,255,255,.07); overflow-x: auto; }
  .tabs button.on { background: #f53003; color: #fff; }
  .list { flex: 1; overflow: auto; font: 12px ui-monospace, monospace; padding-bottom: env(safe-area-inset-bottom); }
  .row { padding: 9px 14px; border-bottom: 1px solid rgba(255,255,255,.05); }
  .line { display: flex; gap: 8px; align-items: baseline; } .line .grow { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .t { color: #a1a09a; } .ok { color: #3fb950; } .redir { color: #58a6ff; } .warn { color: #e3b341; } .bad { color: #ff6b5b; }
  pre { white-space: pre-wrap; word-break: break-word; margin: 8px 0 0; color: #c8c7c2; }
  .empty { padding: 30px; text-align: center; color: #9a9a95; font: 13px system-ui; }
  .status { padding: 6px 12px; font: 12px system-ui; color: #9a9a95; }
</style>
<button class="bubble" aria-label="LaraNative inspector"><svg width="50" height="50" viewBox="10 10 80 80" aria-hidden="true"><path d="M30 28H43V57H70V70H36A6 6 0 0 1 30 64Z" fill="#fff"/><circle cx="63.5" cy="34.5" r="8.6" fill="none" stroke="#fff" stroke-width="3.6"/><circle cx="63.5" cy="34.5" r="3.4" fill="#fff"/></svg><i hidden></i></button>
<div class="sheet" hidden>
  <div class="grip"><span></span></div>
  <div class="head"><span class="brand"><b>Lara</b>Native</span><span class="t">what the app is doing</span><span class="grow"></span><button data-act="clear">Clear</button><button data-act="close">✕</button></div>
  <div class="tabs"></div>
  <div class="status"></div>
  <div class="list"></div>
</div>`;

    const bubble = root.querySelector('.bubble');
    const badge = bubble.querySelector('i');
    const sheet = root.querySelector('.sheet');
    const tabs = [
        ['request', 'Requests', (e) => e.kind === 'request' && !e.asset],
        ['native', 'Native', (e) => e.kind === 'native_call' || e.kind === 'native_event'],
        ['log', 'Logs', (e) => e.kind === 'log'],
        ['all', 'All', () => true],
    ];

    const esc = (text) => String(text).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
    const time = (at) => new Date(at).toLocaleTimeString([], { hour12: false });
    const ms = (micros) => (micros / 1000 < 10 ? (micros / 1000).toFixed(1) : Math.round(micros / 1000)) + 'ms';
    const statusClass = (status) => (status >= 500 ? 'bad' : status >= 400 ? 'warn' : status >= 300 ? 'redir' : 'ok');
    const isProblem = (e) => (e.kind === 'request' && e.status >= 400) || (e.kind === 'native_call' && e.error) || (e.kind === 'log' && e.level === 'ERROR');

    function line(e) {
        switch (e.kind) {
            case 'request':
                return `<span class="grow">${esc(e.method)} ${esc(e.path)}</span><span class="${statusClass(e.status)}">${e.status}</span><span class="t">${ms(e.duration_us)}</span>`;
            case 'native_call':
                return `<span class="grow">${esc(e.function)}</span>${e.error ? '<span class="bad">✗</span>' : '<span class="ok">✓</span>'}<span class="t">${ms(e.duration_us)}</span>`;
            case 'native_event':
                return `<span class="grow">← ${esc(String(e.event).split('\\').pop())}</span>`;
            case 'log':
                return `<span class="${e.level === 'ERROR' ? 'bad' : e.level === 'WARN' ? 'warn' : 't'}">${esc(e.level)}</span><span class="grow">${esc(e.message)}</span>`;
            case 'phone':
                return `<span class="grow">📱 ${esc(e.device)} ${e.connected ? 'connected' : 'disconnected'}</span>`;
            default:
                return `<span class="grow">${esc(e.kind)}</span>`;
        }
    }

    function render() {
        const problems = entries.filter(isProblem).length;
        badge.hidden = problems === 0;
        badge.textContent = problems > 99 ? '99+' : String(problems);
        bubble.classList.toggle('off', !connected);
        if (!open) return;

        root.querySelector('.tabs').innerHTML = tabs
            .map(([id, label, test]) => `<button data-tab="${id}" class="${tab === id ? 'on' : ''}">${label} ${entries.filter(test).length}</button>`)
            .join('');
        root.querySelector('.status').textContent = connected ? 'Connected to the dev server on your computer.' : 'Reconnecting to your computer…';

        const [, , test] = tabs.find(([id]) => id === tab);
        const rows = entries.filter(test).slice().reverse();
        root.querySelector('.list').innerHTML = rows.length
            ? rows
                  .map((e) => `<div class="row" data-id="${e.id}"><div class="line"><span class="t">${time(e.at)}</span>${line(e)}</div>${expanded === e.id ? `<pre>${esc(JSON.stringify(e, null, 2))}</pre>` : ''}</div>`)
                  .join('')
            : '<div class="empty">Nothing yet. Use the app, and what it does shows up here.</div>';
    }

    // The bubble goes where it's dragged, to the nearer side, so it never sits on the app's own
    // buttons for long; it stays there next time...
    const PLACE = '__laranative.bubble';
    const SIZE = 50;
    const MARGIN = 14;
    let place = null;
    try {
        place = JSON.parse(localStorage.getItem(PLACE));
    } catch {}

    function putBubble() {
        if (!place) return;
        const top = Math.min(Math.max(place.y * innerHeight, MARGIN), innerHeight - SIZE - MARGIN);
        bubble.style.left = `${place.side === 'left' ? MARGIN : innerWidth - SIZE - MARGIN}px`;
        bubble.style.top = `${top}px`;
        bubble.style.right = bubble.style.bottom = 'auto';
    }

    let press = null;
    let draggedAt = -Infinity;
    // Opened by the click, not the finger lifting: the sheet then appears under the finger, and the
    // tap's click would land on it...
    bubble.addEventListener('click', (event) => {
        if (event.timeStamp - draggedAt > 400) openSheet();
    });
    bubble.addEventListener('pointerdown', (event) => {
        const box = bubble.getBoundingClientRect();
        press = { id: event.pointerId, x: event.clientX, y: event.clientY, dx: event.clientX - box.left, dy: event.clientY - box.top, moved: false };
        bubble.setPointerCapture(event.pointerId);
    });
    bubble.addEventListener('pointermove', (event) => {
        if (!press || event.pointerId !== press.id) return;
        if (!press.moved && Math.hypot(event.clientX - press.x, event.clientY - press.y) < 8) return;
        press.moved = true;
        bubble.classList.add('dragging');
        bubble.style.left = `${Math.min(Math.max(event.clientX - press.dx, 0), innerWidth - SIZE)}px`;
        bubble.style.top = `${Math.min(Math.max(event.clientY - press.dy, 0), innerHeight - SIZE)}px`;
        bubble.style.right = bubble.style.bottom = 'auto';
    });
    const release = (event) => {
        if (!press || event.pointerId !== press.id) return;
        const moved = press.moved;
        press = null;
        bubble.classList.remove('dragging');
        if (!moved) return;
        draggedAt = event.timeStamp;
        const box = bubble.getBoundingClientRect();
        place = { side: box.left + SIZE / 2 < innerWidth / 2 ? 'left' : 'right', y: box.top / innerHeight };
        try {
            localStorage.setItem(PLACE, JSON.stringify(place));
        } catch {}
        putBubble();
    };
    bubble.addEventListener('pointerup', release);
    bubble.addEventListener('pointercancel', release);
    addEventListener('resize', putBubble);
    putBubble();

    function openSheet() {
        open = true;
        sheet.hidden = false;
        bubble.hidden = true;
        render();
    }
    function closeSheet() {
        open = false;
        sheet.hidden = true;
        sheet.classList.remove('tall');
        sheet.style.transform = '';
        bubble.hidden = false;
    }

    // The sheet follows a finger on its top: pulled down far enough it closes, pulled up it takes
    // the screen, and otherwise it goes back...
    let pull = null;
    for (const handle of [root.querySelector('.grip'), root.querySelector('.head')]) {
        handle.addEventListener('pointerdown', (event) => {
            if (event.target.closest('button')) return;
            pull = { id: event.pointerId, y: event.clientY, at: event.timeStamp, height: sheet.getBoundingClientRect().height };
            handle.setPointerCapture(event.pointerId);
            sheet.classList.add('dragging');
        });
        handle.addEventListener('pointermove', (event) => {
            if (!pull || event.pointerId !== pull.id) return;
            const down = event.clientY - pull.y;
            sheet.style.transform = down > 0 ? `translateY(${down}px)` : '';
            if (down < 0) sheet.style.height = `${Math.min(pull.height - down, innerHeight)}px`;
        });
        const done = (event) => {
            if (!pull || event.pointerId !== pull.id) return;
            const down = event.clientY - pull.y;
            const speed = down / Math.max(event.timeStamp - pull.at, 1);
            const height = pull.height;
            pull = null;
            sheet.classList.remove('dragging');
            sheet.style.height = '';
            sheet.style.transform = '';
            if (down > height / 3 || speed > 0.8) {
                closeSheet();
            } else if (down < -40 || speed < -0.8) {
                sheet.classList.add('tall');
            } else if (down > 40) {
                sheet.classList.remove('tall');
            }
        };
        handle.addEventListener('pointerup', done);
        handle.addEventListener('pointercancel', done);
    }

    root.addEventListener('click', (event) => {
        const target = event.target.closest('[data-act],[data-tab],.row');
        if (!target) return;
        if (target.dataset.act === 'close') {
            closeSheet();
        } else if (target.dataset.act === 'clear') {
            entries.length = 0;
        } else if (target.dataset.tab) {
            tab = target.dataset.tab;
        } else {
            const id = Number(target.dataset.id);
            expanded = expanded === id ? null : id;
        }
        render();
    });

    function add(e) {
        if (entries.some((existing) => existing.id === e.id)) return;
        entries.push(e);
        if (entries.length > KEEP) entries.shift();
    }

    window.__laranative = {
        add(e) {
            add(e);
            render();
        },
        load(list) {
            list.forEach(add);
            render();
        },
        connected(value) {
            connected = value;
            render();
        },
    };

    document.documentElement.appendChild(host);
    render();
})();
