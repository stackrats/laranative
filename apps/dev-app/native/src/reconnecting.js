// A banner over the page while the dev server is away, saying why: the app rebuilding after a
// change, or the compiler's errors, from the dev server's status. LaraNative Dev fills in
// __HOST__ and __STATUS__.
(() => {
    if (document.getElementById('laranative-reconnecting')) return;
    const banner = document.createElement('div');
    banner.id = 'laranative-reconnecting';
    banner.style.cssText = 'position:fixed;top:calc(env(safe-area-inset-top) + 8px);left:10px;right:10px;z-index:2147483647;max-height:75vh;overflow:auto;padding:12px 14px;border-radius:16px;background:#1a1a18;color:#ededec;font:14px/1.4 system-ui;box-shadow:0 10px 30px rgba(0,0,0,.45),inset 0 0 0 1px rgba(255,255,255,.08);transition:background .3s';
    const title = document.createElement('div');
    title.style.cssText = 'font-weight:650;display:flex;align-items:center;gap:8px';
    const spinner = document.createElement('span');
    spinner.style.cssText = 'width:14px;height:14px;flex:none;border-radius:50%;border:2px solid #3a3a35;border-top-color:#f53003;animation:laranative-spin .8s linear infinite';
    const heading = document.createElement('span');
    title.append(spinner, heading);
    const keyframes = document.createElement('style');
    keyframes.textContent = '@keyframes laranative-spin{to{transform:rotate(360deg)}}';
    banner.append(keyframes);
    const detail = document.createElement('div');
    detail.style.cssText = 'color:#c8c8c4;font-size:13px;margin-top:2px;overflow-wrap:anywhere';
    const errors = document.createElement('pre');
    errors.style.cssText = 'display:none;white-space:pre-wrap;word-break:break-word;font:11px/1.45 ui-monospace,monospace;background:#111110;color:#e6e6e3;border-radius:10px;padding:10px;margin:10px 0 0';
    const toggle = document.createElement('button');
    toggle.style.cssText = 'display:none;margin-top:10px;background:#26261f;color:#ededec;border:0;border-radius:10px;padding:7px 12px;font:600 13px system-ui';
    toggle.onclick = () => {
        const open = errors.style.display === 'none';
        errors.style.display = open ? 'block' : 'none';
        toggle.textContent = open ? 'Hide the errors' : 'Show the errors';
    };
    banner.append(title, detail, toggle, errors);
    document.body.appendChild(banner);

    const firstError = (text) => {
        const lines = String(text).split('\n');
        return lines.find((line) => /^error|panicked|Error:/.test(line.trim())) || lines.find((line) => line.trim()) || '';
    };
    const show = (background, label, text, output) => {
        banner.style.background = background;
        heading.textContent = label;
        spinner.style.display = background === '#3a1414' ? 'none' : '';
        detail.textContent = text;
        toggle.style.display = output ? '' : 'none';
        if (!output) errors.style.display = 'none';
        else if (errors.style.display === 'none') toggle.textContent = 'Show the errors';
        errors.textContent = output || '';
    };
    const update = async () => {
        if (!document.getElementById('laranative-reconnecting')) return;
        try {
            const status = await (await fetch(__STATUS__, { cache: 'no-store' })).json();
            if (status.state === 'failed') show('#3a1414', 'The app didn’t build',firstError(status.message) + '. Fix it and save: the app restarts by itself.', status.message);
            else if (status.state === 'building') show('#1a1a18', 'Rebuilding the app…', status.message || '', '');
            else show('#1a1a18', 'Reconnecting…', '', '');
        } catch {
            show('#1a1a18', 'Reconnecting to ' + __HOST__ + '…', 'Is laranative dev still running, and the phone on the same Wi-Fi or plugged in?', '');
        }
        setTimeout(update, 1000);
    };
    update();
})();
