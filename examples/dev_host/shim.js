// WebView2の`window.chrome.webview`を、開発用のサーバーとの通信で再現する。
(() => {
    const view = new URLSearchParams(location.search).get('view') ?? 'Main';
    const listeners = new Set();
    const keys = { shift: false, alt: false, ctrl: false };
    window.devAnswers = [];
    window.devLog = [];

    for (const type of ['keydown', 'keyup', 'mousedown', 'mousemove', 'mouseup']) {
        window.addEventListener(type, event => {
            keys.shift = event.shiftKey;
            keys.alt = event.altKey;
            keys.ctrl = event.ctrlKey;
        }, true);
    }

    const requestSync = (path, body) => {
        const request = new XMLHttpRequest();
        request.open('POST', path, false);
        request.send(JSON.stringify(body));
        return JSON.parse(request.responseText);
    };
    const requestAsync = async (path, body) =>
        (await fetch(path, { method: 'POST', body: JSON.stringify(body) })).json();

    // WebView2の同期プロキシと同じく、値として読めない名前はメソッドとみなす
    const hostObject = path => new Proxy({}, {
        get: (_, name) => {
            if (typeof name !== 'string') return undefined;
            const reply = requestSync('/dev/invoke', { path, name, access: 'get' });
            if (reply.object) return hostObject([...path, name]);
            if (!reply.error) return reply.value;
            return (...args) => {
                const reply = requestSync('/dev/invoke', { path, name, access: 'call', args, keys });
                if (reply.error) throw new Error(`${path.join('.')}.${name}: ${reply.error}`);
                return reply.value;
            };
        },
        set: (_, name, value) => {
            const reply = requestSync('/dev/invoke', { path, name, access: 'put', args: [value] });
            if (reply.error) throw new Error(`${path.join('.')}.${name} = : ${reply.error}`);
            return true;
        },
    });

    const dispatch = data => {
        const event = new MessageEvent('message', { data });
        for (const listener of [...listeners]) listener(event);
    };
    const poll = async () => {
        for (const message of await requestAsync('/dev/poll', { view })) dispatch(message);
    };

    window.chrome = {
        ...window.chrome,
        webview: {
            hostObjects: {
                sync: Object.fromEntries(['config', 'editor', 'preset', 'preferences']
                    .map(name => [name, hostObject([name])])),
            },
            addEventListener: (_, listener) => listeners.add(listener),
            removeEventListener: (_, listener) => listeners.delete(listener),
            postMessage: async message => {
                const answers = window.devAnswers.splice(0);
                const reply = await requestAsync('/dev/message', { view, message, answers });
                window.devAnswers.unshift(...reply.answers);
                window.devLog.push({ message, log: reply.log });
                if (reply.log.length > 0) console.log(message, reply.log);
                await poll();
            },
        },
    };

    window.addEventListener('load', async () => {
        for (const message of await requestAsync('/dev/init', { view })) dispatch(message);
        setInterval(poll, 500);
    });
})();
