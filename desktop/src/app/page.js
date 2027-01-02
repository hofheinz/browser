// Runs in every frame, where the scripts of the page can neither see nor change it. The browser
// fills in the names between @ signs, and calls the functions of `br`.
(() => {
    'use strict';
    const { parse, stringify } = JSON;

    // Questions are answered at once, even while the page is only beginning to load.
    const ask = (...parts) => {
        const request = new XMLHttpRequest();
        const message = new TextEncoder().encode(stringify(parts));
        request.open('POST', '@SCHEME@:ask?' + message.length, false);
        request.send(message);
        return request.responseText;
    };
    const top = () => {
        const all = location.ancestorOrigins;
        return all.length ? all[all.length - 1] : '';
    };
    const note = (what, data) => ask('note', location.href, top(), what, data);
    window['@BRIDGE@'] = {
        frame: (href, origin, top) => {
            const plan = ask('frame', href, origin, top);
            darken(parse(plan).dark);
            return plan;
        },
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

    // ---- Dark pages ----

    let sheet = null, dark = null, isSearching = false;
    const still = new CSSStyleSheet();
    still.replaceSync('*,::before,::after{transition:none!important}');

    const adopt = (root, sheet) => {
        if (!root.adoptedStyleSheets.includes(sheet)) root.adoptedStyleSheets = [...root.adoptedStyleSheets, sheet];
    };
    // Also inside of components, which the style of the page does not reach.
    const adoptAll = root => {
        adopt(root, sheet);
        for (const e of root.querySelectorAll('*')) if (e.shadowRoot) adoptAll(e.shadowRoot);
    };

    // From 0 to 1, or nothing if one can look through the colour.
    const brightness = colour => {
        const [, kind, values] = /^([a-z]+)\((?:[a-z][a-z0-9-]* )?(.*)\)$/.exec(colour) ?? [];
        const [a, b, c, alpha = 1] = (values?.match(/-?[\d.]+(?:e[+-]?\d+)?/g) ?? []).map(Number);
        if (!kind || alpha < .5) return null;
        if (kind === 'rgb' || kind === 'rgba') return (a * .3 + b * .59 + c * .11) / 255;
        return kind === 'color' ? a * .3 + b * .59 + c * .11 : kind.startsWith('ok') ? a : a / 100;
    };
    // Whether the page is dark by itself, in most of five places. As long as there is nothing to be
    // seen, this is not known.
    const isDark = isComplete => {
        const schemes = getComputedStyle(document.documentElement).colorScheme;
        const empty = schemes.includes('dark') && (!schemes.includes('light') || matchMedia('(prefers-color-scheme: dark)').matches) ? 0 : 1;
        const hits = [[.5, .1], [.1, .5], [.5, .5], [.9, .5], [.5, .9]].map(([x, y]) => at(innerWidth * x, innerHeight * y));
        if (!isComplete && hits.every(e => !e || e === document.body || e === document.documentElement)) return false;
        const places = hits.map(e => {
            for (; e; e = e.parentElement ?? e.getRootNode().host) {
                const found = brightness(getComputedStyle(e).backgroundColor);
                if (found !== null) return found;
            }
            return empty;
        });
        return places.filter(b => b < .4).length > 2;
    };

    const check = isComplete => {
        if (!dark || !document.body) return;
        adoptAll(document);
        if (!dark.onlyBright) return;
        // Nothing of this is ever seen, unless something changes its colours slowly.
        adopt(document, still);
        sheet.disabled = true;
        sheet.disabled = isDark(isComplete);
        document.documentElement.offsetWidth;
        document.adoptedStyleSheets = document.adoptedStyleSheets.filter(s => s !== still);
    };

    // With nothing, the page looks as it wants to.
    const darken = style => {
        dark = style ?? null;
        if (!dark && !sheet) return;
        if (!sheet) {
            sheet = new CSSStyleSheet();
            document.addEventListener('DOMContentLoaded', () => check(false));
            // Some pages only begin to draw themselves then.
            addEventListener('load', () => [0, 300, 1500].forEach(time => setTimeout(check, time, time > 1000)));
            new MutationObserver(() => {
                if (isSearching || !dark) return;
                isSearching = true;
                setTimeout(() => {
                    isSearching = false;
                    adoptAll(document);
                    // A page can have been dark only because there was nothing yet.
                    if (sheet.disabled) sheet.disabled = isDark(true);
                }, sheet.disabled ? 50 : 300);
            }).observe(document, { childList: true, subtree: true });
        }
        sheet.replaceSync(dark?.css ?? '');
        sheet.disabled = !dark;
        adopt(document, sheet);
        check(document.readyState === 'complete');
    };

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

    // Some pages replace what was typed by stars, and keep it in an invisible field next to them.
    const isMasked = value => /^([*•●∙·⬤＊])\1*$/u.test(value);
    const twin = (root, e) => [...root.querySelectorAll('input')].find(o => o !== e && (o.id === e.id || o.parentNode === e.parentNode)
        && !isVisible(o) && o.value.length === e.value.length && !isMasked(o.value));

    const contents = () => {
        const root = findForm();
        const fields = {}, twins = [];
        let masked = false;
        for (const [key, e] of root ? named(root) : []) {
            let value = e.type === 'checkbox' ? (e.checked ? e.value : '') : e.value;
            if (e.type === 'password' && isMasked(value)) {
                const other = twin(root, e);
                twins.push(other);
                masked ||= !other;
                value = other?.value;
            }
            if (value) fields[key] = value;
        }
        for (const [key, e] of root ? named(root) : []) if (twins.includes(e)) delete fields[key];
        return { fields, masked };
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

    const change = e => e.dispatchEvent(new Event('change', { bubbles: true }));

    // At once, like something that replaces the whole field.
    const put = (e, value) => {
        const before = e.value;
        e.value = value;
        if (e.value === before) return;
        e.dispatchEvent(new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertReplacementText', data: value }));
        change(e);
    };

    // ---- Typing like a person ----

    // There are pages that only look at the last letter when a field changes, that only look when a
    // key is released, or that deal with every key themselves.

    const pause = time => new Promise(done => setTimeout(done, time));

    // What a keyboard says about a letter. The numbers are those of an American keyboard, and some of
    // them are also the codes of other characters: 46 is a dot, but also the key Delete.
    const plainKeys = "`1234567890-=[]\\;',./ ", shiftedKeys = '~!@#$%^&*()_+{}|:"<>?';
    const numbers = { '`': 192, '-': 189, '=': 187, '[': 219, ']': 221, '\\': 220, ';': 186, "'": 222, ',': 188, '.': 190, '/': 191, ' ': 32 };
    const codes = { '`': 'Backquote', '-': 'Minus', '=': 'Equal', '[': 'BracketLeft', ']': 'BracketRight', '\\': 'Backslash', ';': 'Semicolon', "'": 'Quote', ',': 'Comma', '.': 'Period', '/': 'Slash', ' ': 'Space' };
    const keyOf = letter => {
        const shifted = shiftedKeys.indexOf(letter);
        const base = shifted < 0 ? letter.toLowerCase() : plainKeys[shifted];
        const isDigit = /^[0-9]$/.test(base), isLetter = /^[a-z]$/.test(base);
        const keyCode = isDigit || isLetter ? base.toUpperCase().charCodeAt(0) : numbers[base] ?? 0;
        return { key: letter, code: isDigit ? `Digit${base}` : isLetter ? `Key${base.toUpperCase()}` : codes[base] ?? '', keyCode, shiftKey: base !== letter };
    };
    const backspace = { key: 'Backspace', code: 'Backspace', keyCode: 8 };

    // Whether the page has nothing against it.
    const send = (e, type, more) => e.dispatchEvent(new KeyboardEvent(type, { bubbles: true, cancelable: true, composed: true, view: window, ...more }));

    // Puts a letter where the cursor is, or removes what is selected. This is what the engine does
    // for a real key, and the page cannot tell the difference. It can have moved the cursor to
    // another field, or the field is invisible. Then this is as close as it gets.
    const write = (e, letter) => {
        const what = { bubbles: true, composed: true, inputType: letter ? 'insertText' : 'deleteContentBackward', data: letter || null };
        if (!e.dispatchEvent(new InputEvent('beforeinput', { ...what, cancelable: true }))) return;
        if (active() === e) return document.execCommand(letter ? 'insertText' : 'delete', false, letter);
        e.value = letter ? e.value + letter : '';
        e.dispatchEvent(new InputEvent('input', what));
    };

    // Without the focus of the window, the engine tells the page nothing about that of the field.
    const enter = e => {
        if (active() !== e) e.focus();
        if (active() === e && !document.hasFocus()) for (const [type, bubbles] of [['focus', false], ['focusin', true]]) e.dispatchEvent(new FocusEvent(type, { bubbles, composed: true }));
        for (const type of ['mousedown', 'mouseup', 'click']) e.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, composed: true, view: window, detail: 1 }));
    };
    const leave = e => {
        for (const [type, bubbles] of [['blur', false], ['focusout', true]]) e.dispatchEvent(new FocusEvent(type, { bubbles, composed: true }));
    };

    // Whether a field has accepted a value. It may show something else: stars, or spaces in between.
    const holds = (e, value) => {
        const letters = text => text.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');
        return e.value === value
            || isMasked(e.value) && e.value.length === value.length
            || e.maxLength > 0 && e.value === value.slice(0, e.maxLength)
            || e.type !== 'password' && letters(value) !== '' && letters(e.value) === letters(value);
    };

    const canType = (e, value) => ['text', 'password', 'email', 'tel', 'url', 'search', 'textarea'].includes(e.type) || (e.type === 'number' && /^\d+$/.test(value));
    const isClosed = e => e.disabled || e.readOnly;

    // Returns whether the field could be filled in.
    const typeInto = async (e, value, how) => {
        if (e.localName !== 'textarea') value = value.replace(/[\r\n]/g, '');
        if (isVisible(e)) enter(e);
        // Some fields can only be changed after something has happened in others, or in them.
        for (let i = 0; i < 20 && isClosed(e); i++) await pause(50);
        if (isClosed(e)) return false;
        // Nothing to do. The page knows it already.
        if (e.value === value) return true;
        if (!how.letters || value.length > 500 || !canType(e, value)) {
            put(e, value);
            return true;
        }
        if (e.value) {
            e.select();
            if (send(e, 'keydown', backspace)) write(e, '');
            send(e, 'keyup', backspace);
            await pause(how.delay);
        }
        for (const letter of value) {
            if (letter === '\n') {
                write(e, letter);
                continue;
            }
            const key = keyOf(letter), code = letter.codePointAt(0);
            // A page that stops a key wants to deal with it on its own.
            if (send(e, 'keydown', key) && send(e, 'keypress', { ...key, keyCode: code, charCode: code })) write(e, letter);
            send(e, 'keyup', key);
            // So that the page can do what it does after each letter.
            await pause(how.delay);
            if (!e.isConnected) return false;
        }
        if (!holds(e, value)) put(e, value);
        // Otherwise, the engine does it when the cursor leaves the field.
        if (active() !== e) change(e);
        return true;
    };

    const choose = (e, value) => {
        if (isClosed(e)) return false;
        if (e.type === 'radio' || e.type === 'checkbox') {
            e.focus();
            if (e.checked !== (e.type === 'radio' || value === 'on' || value === e.value)) e.click();
            return true;
        }
        const option = [...e.options].find(o => o.value === value) ?? [...e.options].find(o => o.text.trim() === value);
        if (!option) return false;
        e.focus();
        put(e, option.value);
        return true;
    };

    // Returns how many fields there are to fill in. How many were is reported later, under this id.
    const fill = (fields, id, how) => {
        const root = findForm();
        if (!root) return 0;
        const normal = type => type || 'text';
        const all = inputs(root), jobs = new Map(), missing = [];
        for (const [key, value] of Object.entries(fields)) {
            const { name, type, number } = parseKey(key);
            const fits = all.filter(e => normal(typeOf(e)) === normal(type) && (type !== 'radio' || e.value === value));
            const byName = fits.filter(e => (e.getAttribute('name') ?? '') === name);
            const same = byName.length || !name ? byName : fits.filter(e => e.id === name);
            const nth = type === 'radio' ? 0 : number - 1;
            const e = same.filter(e => !isClosed(e))[nth] ?? same[nth];
            if (e) jobs.set(e, value);
            else missing.push({ type, value });
        }
        // Names of fields change now and then. If there is only one password on both sides, it is
        // clear what belongs to it, and the same for what comes before it.
        const wanted = missing.filter(m => m.type === 'password');
        const passwords = secret(root).filter(e => !isClosed(e) && isVisible(e));
        const names = Object.keys(fields).map(parseKey).filter(k => k.type === 'password');
        if (wanted.length === 1 && names.length === 1 && passwords.length === 1 && !jobs.has(passwords[0])) {
            const isLogin = e => isEditable(e) && e.type !== 'password' && isVisible(e) && !jobs.has(e);
            const before = all.slice(0, all.indexOf(passwords[0])).filter(isLogin).at(-1);
            const login = missing.filter(m => ['', 'text', 'email', 'tel'].includes(m.type));
            if (before && login.length === 1) jobs.set(before, login[0].value);
            jobs.set(passwords[0], wanted[0].value);
        }
        // From top to bottom, but text last, as a choice can change which fields there are. So the
        // cursor ends up where Return sends the form.
        const isText = e => isInput(e) && e.type !== 'radio' && e.type !== 'checkbox';
        const order = [...jobs].sort(([a], [b]) => isText(a) - isText(b) || all.indexOf(a) - all.indexOf(b));
        (async () => {
            // The program that was asked for the password may have had the focus until now.
            if (window.top !== window) window.focus();
            for (let i = 0; i < 20 && !document.hasFocus(); i++) await pause(25);
            let done = 0, last = null;
            for (const [e, value] of order) {
                if (isText(e) ? await typeInto(e, value, how) : choose(e, value)) done++;
                last = e;
            }
            if (last && active() === last && isText(last)) {
                change(last);
                leave(last);
                // Otherwise, the page would see the cursor arrive when the window gets the focus back,
                // and there are fields that become empty then.
                if (!document.hasFocus()) active()?.blur?.();
            }
            note('filled', [id, done]);
        })();
        return order.length;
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
        hints, label, typed, clear, scroll, form, contents, fill, text, setText, selection, address, darken,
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
