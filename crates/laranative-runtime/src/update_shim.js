// While an update over the air is on trial, says when its page is up, or that it can't be: the app
// keeps the update, or goes back to what it had when it next starts.
(() => {
    if (window.top !== window || window.__laranativeTrial) return;
    window.__laranativeTrial = true;

    const COMMAND = 'laranative_update_trial';
    // How long a page that broke may stay blank, while it can be seen...
    const BLANK_MS = 5000;
    const EVERY_MS = 250;
    let broken = null;
    let blank = 0;

    // A script that threw, or never loaded (these don't bubble, so they're caught on the way down)...
    window.addEventListener(
        'error',
        (event) => {
            const element = event.target;
            if (event instanceof ErrorEvent) broken ??= event.message || 'a script failed';
            else if (element instanceof HTMLScriptElement) broken ??= `${element.src} didn't load`;
        },
        true,
    );
    // ...or a page's own chunk, which Inertia imports.
    window.addEventListener('unhandledrejection', (event) => {
        broken ??= String(event.reason?.message ?? event.reason ?? 'a promise was rejected');
    });

    // Inertia names the element its page is mounted in; a page without one is up once it's loaded.
    const isUp = () => {
        const id = document.querySelector('script[data-page]')?.dataset.page || 'app';
        const root = document.getElementById(id) ?? document.querySelector('[data-page]:not(script)');
        if (root) return root.childElementCount > 0 || root.textContent.trim() !== '';
        return document.readyState === 'complete' && document.body?.childElementCount > 0;
    };

    const isSeen = () => document.visibilityState === 'visible';

    // Answers whether the update was left because of it: a page that breaks later isn't its doing.
    const tell = (said) =>
        window.__TAURI_INTERNALS__.invoke(COMMAND, said).catch((error) => {
            console.error(error);
            return false;
        });

    // iOS may start the app in the background, which isn't a try at the update until it's opened...
    tell({ seen: isSeen() });
    document.addEventListener('visibilitychange', () => tell({ seen: isSeen() }));

    const timer = setInterval(() => {
        if (!isSeen() || document.readyState === 'loading') return;
        if (isUp()) {
            clearInterval(timer);
            tell({ works: true });
            return;
        }
        if (broken === null) return;
        blank += EVERY_MS;
        if (blank < BLANK_MS) return;
        clearInterval(timer);
        tell({ works: false, reason: broken }).then((left) => left && explain());
    }, EVERY_MS);

    // Better than a blank page: the next start is the one that works...
    const explain = () => {
        const notice = document.createElement('p');
        notice.textContent = 'Something went wrong. Close the app, then open it again.';
        notice.style.cssText =
            'position:fixed;inset:0;margin:0;padding:2rem;display:grid;place-items:center;text-align:center;' +
            'font:1rem system-ui;color:CanvasText;background:Canvas';
        document.body?.append(notice);
    };
})();
