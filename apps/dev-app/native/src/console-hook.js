// What a page from the dev server prints to its console, sent to the dev server: console calls,
// uncaught errors and rejected promises, and scripts, styles and images that didn't load. It runs
// before the page's own scripts, and keeps what's printed until LaraNative Dev says where to send
// it, once the page has loaded.
(() => {
  if (window.__laranativeConsole || location.protocol !== 'http:' || location.hostname === 'tauri.localhost') return;

  const queue = [];
  let config = null;
  let timer = null;

  // Values as DevTools shows them: `{id: 3, body: "Hi"}`, `[1, 2, …]`, nested ones in short...
  const text = (value, depth = 0) => {
    if (typeof value === 'string') return depth ? JSON.stringify(value) : value;
    if (value === null || (typeof value !== 'object' && typeof value !== 'function')) return String(value);
    if (typeof value === 'function') return depth ? 'ƒ' : String(value);
    if (value instanceof Error) return `${value.name}: ${value.message}`;
    try {
      if (Array.isArray(value)) {
        if (depth > 1) return `Array(${value.length})`;
        const items = value.slice(0, 10).map((item) => text(item, depth + 1));
        return `[${items.join(', ')}${value.length > 10 ? ', …' : ''}]`;
      }
      if (depth > 1) return '{…}';
      const keys = Object.keys(value);
      const items = keys.slice(0, 8).map((key) => `${key}: ${text(value[key], depth + 1)}`);
      return `{${items.join(', ')}${keys.length > 8 ? ', …' : ''}}`;
    } catch {
      return String(value);
    }
  };

  // `console.log('saved %s', name)` as the browser prints it...
  const format = (args) => {
    if (typeof args[0] !== 'string' || args.length < 2 || !/%[sdifoOc%]/.test(args[0])) return args.map((arg) => text(arg)).join(' ');
    let next = 1;
    const head = args[0].replace(/%([sdifoOc%])/g, (match, directive) => {
      if (directive === '%') return '%';
      if (directive === 'c') return (next++, '');
      return next < args.length ? text(args[next++]) : match;
    });
    return [head, ...args.slice(next).map((arg) => text(arg))].join(' ');
  };

  const stackOf = (error) => (error && typeof error.stack === 'string' ? error.stack.split('\n').slice(1).join('\n') || undefined : undefined);

  const flush = () => {
    timer = null;
    if (!config || !queue.length) return;
    const lines = queue.splice(0, 100);
    // The webview's session cookie says it's the phone's: the page never sees the token...
    const url = `/_laranative/console?device=${encodeURIComponent(config.device)}`;
    fetch(url, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(lines), keepalive: true, credentials: 'same-origin' }).catch(() => {});
    if (queue.length) schedule();
  };
  const schedule = () => {
    if (!timer) timer = setTimeout(flush, 200);
  };
  const add = (level, message, source, stack) => {
    if (queue.length >= 500) return;
    queue.push({ level, message: String(message).slice(0, 4000), source, stack });
    schedule();
  };

  for (const level of ['log', 'info', 'warn', 'error', 'debug']) {
    const original = console[level];
    console[level] = function (...args) {
      try {
        const message = format(args);
        // Vite says so each time it updates the page, and React suggests its DevTools on each
        // load: that's hot reload and React working, not news...
        const routine = (message.startsWith('[vite]') && level !== 'error' && level !== 'warn') || message.startsWith('Download the React DevTools');
        if (!routine) {
          add(level, message, undefined, level === 'error' ? stackOf(args.find((arg) => arg instanceof Error)) : undefined);
        }
      } catch {}
      return original.apply(this, args);
    };
  }

  window.addEventListener('error', (event) => {
    const target = event.target;
    if (target && target !== window && (target.src || target.href)) {
      add('error', `Failed to load ${target.src || target.href}`);
      return;
    }
    const where = event.filename ? `${event.filename}:${event.lineno}` : undefined;
    add('error', `Uncaught ${event.error ? text(event.error) : event.message}`, where, stackOf(event.error));
  }, true);

  window.addEventListener('unhandledrejection', (event) => {
    add('error', `Uncaught (in promise) ${text(event.reason)}`, undefined, stackOf(event.reason));
  });

  window.__laranativeConsole = {
    configure(next) {
      config = next;
      schedule();
    },
  };
})();
