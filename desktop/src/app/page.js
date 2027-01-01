// Runs in every frame, where the scripts of the page can neither see nor change it. The browser
// fills in the names between @ signs, and calls the functions of `br`.
(() => {
    'use strict';
    const { parse, stringify } = JSON;

    // Questions are answered at once, even while the page is only beginning to load.
    const ask = (...parts) => {
        const request = new XMLHttpRequest();
        request.open('POST', '@SCHEME@:ask', false);
        request.send(stringify(parts));
        return request.responseText;
    };
    const top = () => {
        const all = location.ancestorOrigins;
        return all.length ? all[all.length - 1] : '';
    };
    const note = (what, data) => ask('note', location.href, top(), what, data);
    window['@BRIDGE@'] = {
        frame: (href, origin, top) => ask('frame', href, origin, top),
        generic: (href, origin, top, names) => ask('generic', href, origin, top, names),
        blocked: url => parse(ask('blocked', location.href, top(), url)),
        report: report => ask('report', location.href, top(), report),
    };

    // ---- Text fields ----

    const notText = ['button', 'checkbox', 'color', 'file', 'hidden', 'image', 'radio', 'range', 'reset', 'submit'];
    const isInput = e => e?.localName === 'input' || e?.localName === 'textarea';
    const isEditable = e => !!e && (e.isContentEditable || (isInput(e) && !e.disabled && !e.readOnly && !notText.includes(e.type)));
    // Also inside of components.
    const active = () => {
        let e = document.activeElement;
        while (e?.shadowRoot?.activeElement) e = e.shadowRoot.activeElement;
        return e;
    };

    addEventListener('mousedown', event => {
        if (!event.isTrusted || event.button) return;
        const target = event.composedPath()[0];
        const label = target.closest?.('label');
        note('click', isEditable(target) || isEditable(label?.control));
    }, true);
    addEventListener('focusin', event => {
        if (document.hasFocus() && isEditable(event.composedPath()[0])) note('focus', true);
    }, true);

    // ---- Hints ----

    let found = [], labels = [], host = null;

    const clear = () => {
        host?.remove();
        host = null;
        found = [];
        labels = [];
    };

    const contains = (e, other) => {
        for (let node = other; node; node = node.parentNode ?? node.host) if (node === e) return true;
        return false;
    };
    const at = (x, y) => {
        let e = document.elementFromPoint(x, y);
        for (let inner; (inner = e?.shadowRoot?.elementFromPoint(x, y)) && inner !== e;) e = inner;
        return e;
    };
    // A place where a click really hits the element, and not something above it.
    const point = e => {
        let rects = [...e.getClientRects()];
        // Links around pictures can be empty themselves.
        if (!rects.some(r => r.width > 1 && r.height > 1)) rects = [...e.children].flatMap(c => [...c.getClientRects()]);
        for (const r of rects) {
            const left = Math.max(r.left, 0), top = Math.max(r.top, 0);
            const right = Math.min(r.right, innerWidth), bottom = Math.min(r.bottom, innerHeight);
            if (right - left < 2 || bottom - top < 2) continue;
            for (const [fx, fy] of [[.5, .5], [.1, .5], [.9, .5], [.5, .1], [.5, .9]]) {
                const x = left + (right - left) * fx, y = top + (bottom - top) * fy;
                const hit = at(x, y);
                if (hit && (contains(e, hit) || contains(hit, e) && hit.localName === 'label')) return { x, y, left, top };
            }
        }
        return null;
    };
    const address = e => {
        const link = e.closest('a[href], area[href]');
        // In pictures, it is as it was written.
        if (link) return URL.parse(link.href?.baseVal ?? link.href, link.baseURI)?.href ?? '';
        return e.currentSrc || (typeof e.src === 'string' ? e.src : '');
    };

    const all = selector => {
        const result = [];
        const walk = root => {
            result.push(...root.querySelectorAll(selector));
            for (const e of root.querySelectorAll('*')) if (e.shadowRoot) walk(e.shadowRoot);
        };
        walk(document);
        return result;
    };

    const hints = selector => {
        clear();
        for (const e of all(selector)) {
            if (!e.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue;
            const place = point(e);
            // What is inside of another one and leads to the same is the same.
            if (!place || found.some(f => contains(f.e, e) && f.place.x === place.x && f.place.y === place.y)) continue;
            found.push({ e, place });
        }
        return found.map(({ e }) => [address(e), isEditable(e)]);
    };

    const label = (texts, style, typedStyle) => {
        host?.remove();
        host = document.createElement('div');
        host.style.cssText = 'all:initial!important;position:fixed!important;inset:0!important;pointer-events:none!important;z-index:2147483647!important;border:0!important;background:none!important;width:auto!important;height:auto!important;overflow:visible!important';
        const root = host.attachShadow({ mode: 'closed' });
        labels = found.map(({ place }, i) => {
            const text = texts[i];
            if (!text) return null;
            const box = document.createElement('span');
            box.style.cssText = style;
            box.style.position = 'fixed';
            box.style.left = `${Math.max(place.left, 0)}px`;
            box.style.top = `${Math.max(place.top, 0)}px`;
            box.style.whiteSpace = 'pre';
            const typed = document.createElement('span'), rest = document.createElement('span');
            typed.style.cssText = typedStyle;
            rest.textContent = text;
            box.append(typed, rest);
            root.append(box);
            return { box, typed, rest, text };
        });
        (document.fullscreenElement ?? document.documentElement).append(host);
        // Above dialogs, too.
        try {
            host.popover = 'manual';
            host.showPopover();
        } catch { }
    };

    const typed = text => {
        for (const l of labels) {
            if (!l) continue;
            const fits = l.text.toLowerCase().startsWith(text.toLowerCase());
            l.box.style.display = fits ? '' : 'none';
            l.typed.textContent = l.text.slice(0, text.length);
            l.rest.textContent = l.text.slice(text.length);
        }
    };

    const focus = e => {
        window.focus();
        e.focus();
        if (isInput(e)) {
            // Not every type of field has a cursor.
            try {
                e.setSelectionRange(e.value.length, e.value.length);
            } catch { }
        } else if (e.isContentEditable) {
            getSelection().selectAllChildren(e);
            getSelection().collapseToEnd();
        }
        return isEditable(active());
    };

    // ---- Scrolling ----

    const scrolls = (e, vertical) => {
        if (!e || e === document.body || e === document.documentElement) return false;
        const overflow = getComputedStyle(e)[vertical ? 'overflowY' : 'overflowX'];
        if (!['auto', 'scroll'].includes(overflow)) return false;
        return vertical ? e.scrollHeight > e.clientHeight + 1 : e.scrollWidth > e.clientWidth + 1;
    };
    const around = (e, vertical) => {
        for (; e; e = e.parentElement ?? e.getRootNode().host) if (scrolls(e, vertical)) return e;
        return null;
    };
    const scrollTarget = vertical => {
        const page = document.scrollingElement ?? document.documentElement;
        const inside = around(active() === document.body ? null : active(), vertical);
        if (inside) return inside;
        const moves = vertical ? page.scrollHeight > innerHeight + 1 : page.scrollWidth > innerWidth + 1;
        // Some pages only contain one large area that scrolls.
        return moves ? page : around(at(innerWidth / 2, innerHeight / 2), vertical) ?? page;
    };

    // `force`: also if the cursor is in another frame.
    const scroll = (where, count, step, force) => {
        const e = active();
        if (!force && (e?.localName === 'iframe' || e?.localName === 'frame' || (depth && !document.hasFocus()))) return false;
        const vertical = !['left', 'right'].includes(where);
        const target = scrollTarget(vertical);
        const view = target === document.scrollingElement ? innerHeight : target.clientHeight;
        const n = count ?? 1;
        const end = target.scrollHeight - view;
        const before = [target.scrollLeft, target.scrollTop];
        const by = (x, y) => target.scrollBy({ left: x, top: y, behavior: 'instant' });
        const to = y => target.scrollTo({ top: y, behavior: 'instant' });
        // A little of what was there stays visible.
        const page = Math.max(view - 40, view * .8);
        switch (where) {
            case 'up': by(0, -step * n); break;
            case 'down': by(0, step * n); break;
            case 'left': by(-step * n, 0); break;
            case 'right': by(step * n, 0); break;
            case 'page-up': by(0, -page * n); break;
            case 'page-down': by(0, page * n); break;
            case 'half-up': by(0, -view / 2 * n); break;
            case 'half-down': by(0, view / 2 * n); break;
            case 'top': to(count === null ? 0 : end * count / 100); break;
            case 'bottom': to(count === null ? end : end * count / 100); break;
            default:
                if (where.endsWith('%')) to(end * parseFloat(where) / 100); else by(0, parseFloat(where) * n);
        }
        return !depth || force || before[0] !== target.scrollLeft || before[1] !== target.scrollTop;
    };
    const depth = window === top ? 0 : 1;

    // ---- Forms ----

    // What is not for the user to fill in, or can contain something that is only valid once.
    const skipped = ['button', 'file', 'hidden', 'image', 'reset', 'search', 'submit'];
    const inputs = root => [...root.querySelectorAll('input, select, textarea')].filter(e => !skipped.includes(e.type));
    const isVisible = e => e.checkVisibility({ visibilityProperty: true });
    const secret = root => inputs(root).filter(e => e.type === 'password');
    const typeOf = e => e.localName === 'input' ? e.getAttribute('type')?.toLowerCase() ?? '' : e.localName;
    const types = ['checkbox', 'color', 'date', 'datetime-local', 'email', 'month', 'number', 'password', 'radio', 'range', 'select', 'tel', 'text', 'textarea', 'time', 'url', 'week'];

    // The form with the cursor, or one with a password, or the only one. Fields need not be in a form.
    const findForm = () => {
        const e = active();
        if (isInput(e) || e?.localName === 'select') return e.form ?? e.getRootNode();
        const password = all('input[type=password]').find(isVisible);
        if (password) return password.form ?? password.getRootNode();
        const forms = [...document.forms].filter(f => inputs(f).some(isVisible));
        return forms[0] ?? (inputs(document).some(isVisible) ? document : null);
    };

    // Names as in the format of the password manager, each only once.
    const named = root => {
        const names = new Map();
        for (const e of inputs(root)) {
            const name = e.getAttribute('name') ?? '', type = typeOf(e);
            if (!name && !type) continue;
            // One of several choices.
            if (e.type === 'radio' && !e.checked) continue;
            let key = `field.${name}` + (type ? `:${type}` : name.includes(':') ? ':text' : '');
            for (let n = 2; names.has(key); n++) key = `field.${name}:${type || 'text'}#${n}`;
            names.set(key, e);
        }
        return names;
    };

    const form = () => {
        const root = findForm();
        if (!root) return null;
        const e = active();
        return { focus: document.hasFocus() && inputs(root).includes(e), password: secret(root).some(isVisible), fields: inputs(root).length };
    };

    const contents = () => {
        const root = findForm();
        const result = {};
        if (root) {
            for (const [key, e] of named(root)) {
                const value = e.type === 'checkbox' ? (e.checked ? e.value : '') : e.value;
                if (value) result[key] = value;
            }
        }
        return result;
    };

    const parseKey = key => {
        let rest = key.slice('field.'.length), number = 1;
        const again = /^(.*)#(\d+)$/s.exec(rest);
        if (again && Number(again[2]) > 1) [rest, number] = [again[1], Number(again[2])];
        const colon = rest.lastIndexOf(':');
        const type = rest.slice(colon + 1).toLowerCase();
        // A colon can also be part of the name.
        const hasType = colon >= 0 && types.includes(type);
        return { name: hasType ? rest.slice(0, colon) : rest, type: hasType ? type : '', number };
    };

    const put = (e, value) => {
        e.focus();
        const before = [e.value, e.checked].join();
        if (e.type === 'checkbox') {
            if (e.checked !== (value === 'on' || value === e.value)) e.click();
            return;
        }
        if (e.localName === 'select') {
            const option = [...e.options].find(o => o.value === value) ?? [...e.options].find(o => o.text.trim() === value);
            if (!option) return;
            e.value = option.value;
        } else {
            e.value = value;
        }
        if ([e.value, e.checked].join() === before) return;
        // As if someone had typed it.
        e.dispatchEvent(new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertReplacementText', data: value }));
        e.dispatchEvent(new Event('change', { bubbles: true }));
    };

    const fill = fields => {
        const root = findForm();
        if (!root) return [];
        const open = inputs(root).filter(e => !e.disabled && !e.readOnly);
        const normal = type => type || 'text';
        const done = [], missing = [];
        for (const [key, value] of Object.entries(fields)) {
            const { name, type, number } = parseKey(key);
            const same = open.filter(e => (e.getAttribute('name') ?? '') === name && normal(typeOf(e)) === normal(type));
            const e = normal(type) === 'radio' ? same.find(e => e.value === value) : same[number - 1];
            if (!e) {
                missing.push({ key, type, value });
                continue;
            }
            if (e.type === 'radio') {
                if (!e.checked) e.click();
            } else {
                put(e, value);
            }
            done.push(e);
        }
        // Names of fields change now and then. If there is only one password on both sides, it is
        // clear what belongs to it, and the same for what comes before it.
        const wanted = missing.filter(m => m.type === 'password');
        const passwords = secret(root).filter(e => open.includes(e) && isVisible(e));
        const names = Object.keys(fields).map(parseKey).filter(k => k.type === 'password');
        if (wanted.length === 1 && names.length === 1 && passwords.length === 1 && !done.includes(passwords[0])) {
            const isLogin = e => isEditable(e) && e.type !== 'password' && isVisible(e) && !done.includes(e);
            const before = open.slice(0, open.indexOf(passwords[0])).filter(isLogin).at(-1);
            const login = missing.filter(m => ['', 'text', 'email', 'tel'].includes(m.type));
            if (before && login.length === 1) {
                put(before, login[0].value);
                done.push(before);
            }
            put(passwords[0], wanted[0].value);
            done.push(passwords[0]);
        }
        return done.length;
    };

    // ---- Everything else ----

    const text = () => {
        const e = active();
        if (!isEditable(e)) return null;
        return isInput(e) ? e.value : e.innerText;
    };
    const setText = value => {
        const e = active();
        if (!isEditable(e)) return false;
        if (isInput(e)) {
            put(e, value);
        } else {
            getSelection().selectAllChildren(e);
            document.execCommand('insertText', false, value);
        }
        return true;
    };
    const selection = () => {
        const e = active();
        if (isInput(e) && e.type !== 'password' && e.selectionStart !== null) return e.value.slice(e.selectionStart, e.selectionEnd);
        return String(getSelection());
    };

    window.br = {
        hints, label, typed, clear, scroll, form, contents, fill, text, setText, selection, address,
        point: i => found[i] && found[i].e.isConnected ? point(found[i].e) : null,
        focus: i => found[i] ? focus(found[i].e) : false,
        // Where a place in the nth of these frames is in this document, unless something covers it.
        within: (n, count, x, y) => {
            const inner = window.length === count ? window[n] : null;
            const e = inner && all('iframe, frame, object, embed').find(e => e.contentWindow === inner);
            if (!e) return null;
            const r = e.getBoundingClientRect(), style = getComputedStyle(e);
            const left = r.left + (e.clientLeft + parseFloat(style.paddingLeft) + x) * (r.width / e.offsetWidth);
            const top = r.top + (e.clientTop + parseFloat(style.paddingTop) + y) * (r.height / e.offsetHeight);
            return at(left, top) === e ? { x: left, y: top } : null;
        },
        activate: i => {
            const e = found[i]?.e;
            if (!e) return;
            e.focus();
            e.click();
        },
        input: n => {
            const fields = all('input, textarea, [contenteditable]').filter(e => isEditable(e) && isVisible(e));
            return fields.length ? focus(fields[Math.min(n, fields.length) - 1]) : false;
        },
    };
})();
