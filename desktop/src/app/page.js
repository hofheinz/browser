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
        for (const e of root.querySelectorAll('*')) {
            if (!judged.has(e)) fresh.add(e);
            if (e.shadowRoot) adoptAll(e.shadowRoot);
        }
    };

    // From 0 to 1, or nothing if one can look through the colour.
    const brightness = (colour, least = .5) => {
        const [, kind, values] = /^([a-z]+)\((?:[a-z][a-z0-9-]* )?(.*)\)$/.exec(colour) ?? [];
        const [a, b, c, alpha = 1] = (values?.match(/-?[\d.]+(?:e[+-]?\d+)?/g) ?? []).map(Number);
        if (!kind || alpha < least) return null;
        if (kind === 'rgb' || kind === 'rgba') return (a * .3 + b * .59 + c * .11) / 255;
        return kind === 'color' ? a * .3 + b * .59 + c * .11 : kind.startsWith('ok') ? a : a / 100;
    };
    // Whether the page is made for dark colours, so that it is dark where it says nothing.
    const isForDark = () => {
        const style = getComputedStyle(document.documentElement).colorScheme;
        const schemes = style === 'normal' ? document.querySelector('meta[name=color-scheme]')?.content ?? '' : style;
        return schemes.includes('dark') && (!schemes.includes('light') || matchMedia('(prefers-color-scheme: dark)').matches);
    };
    // Whether the page is dark by itself, in most of five places. As long as there is nothing to be
    // seen, this is not known.
    const isDark = isComplete => {
        const empty = isForDark() ? 0 : 1;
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

    // Backgrounds that the style has to change get a mark, which is a word in an attribute. Pages can
    // see it, like all colours that they have. Its name is another one in each document, or all sites
    // of a session would know that this is the same browser.
    const MARK = 'x' + crypto.getRandomValues(new Uint32Array(2)).join('');
    let judged = new WeakSet(), styles = 0, isWaiting = false;
    const fresh = new Set(), changes = new WeakMap();

    const isLarge = (width, height) => width >= 300 && height >= 40;
    // Whether there is something in front of the background of an element.
    const isBehind = (e, box) => {
        if (e.localName === 'select' || e.localName === 'textarea') return true;
        if (e.localName === 'input') return !!(e.value || e.placeholder) || !notText.includes(e.type);
        // Texts for other programs are out of sight, or as small as a dot.
        const isSeen = r => r.width >= 4 && r.height >= 4 && r.right > box.left && r.left < box.right && r.bottom > box.top && r.top < box.bottom;
        let n = 0;
        for (const child of e.childNodes) {
            if (++n > 50) return true;
            if (child.nodeType === Node.ELEMENT_NODE) {
                if (isSeen(child.getBoundingClientRect())) return true;
            } else if (child.nodeType === Node.TEXT_NODE && child.data.trim()) {
                const range = document.createRange();
                range.selectNodeContents(child);
                if (isSeen(range.getBoundingClientRect())) return true;
            }
        }
        return false;
    };
    // The parts of a list, without those of lists inside of it.
    const parts = text => {
        const all = [''];
        let depth = 0;
        for (const [token] of text.matchAll(/"(?:[^"\\]+|\\.)*"|[(),]|[^"(),]+/g)) {
            depth += (token === '(') - (token === ')');
            if (token === ',' && !depth) all.push('');
            else all[all.length - 1] += token;
        }
        return all.map(part => part.trim());
    };
    // Whether these backgrounds are light, or pictures of which that is not known.
    const kindOf = (style, width, height, isBehind, isField) => {
        const sizes = parts(style.backgroundSize), repeats = parts(style.backgroundRepeat);
        const kinds = parts(style.backgroundImage).map((image, i) => {
            if (image === 'none') return null;
            const isGradient = /^[a-z-]+-gradient\(/.test(image);
            const [x, y = 'auto'] = sizes[i % sizes.length].split(' ');
            const [across, down = across === 'repeat-x' ? 'no-repeat' : across === 'repeat-y' ? 'repeat' : across] = repeats[i % repeats.length].split(' ');
            // How much of the element it covers, if that is known.
            const share = (size, whole, repeat) =>
                repeat !== 'no-repeat' || x === 'cover' || (isGradient && size === 'auto') ? 1 :
                size.endsWith('%') ? parseFloat(size) / 100 : size.endsWith('px') ? parseFloat(size) / whole : null;
            const shares = [share(x, width, across === 'repeat-y' ? 'no-repeat' : across), share(y, height, down)];
            const isCovered = shares.every(s => s === null) ? isLarge(width, height) && !isField : shares.every(s => s === null || s >= .5);
            if (!isCovered) return null;
            if (!isGradient) return isBehind ? 'picture' : null;
            const colours = image.match(/[a-z]+\([^()]*\)/g) ?? [];
            return (isBehind || isLarge(width, height)) && colours.some(c => brightness(c) > .4) ? 'light' : null;
        });
        return kinds.find(k => k === 'picture') ?? kinds.find(k => k);
    };
    const marksOf = e => {
        const box = e.getBoundingClientRect();
        if (!box.width || !box.height) return '';
        const isField = ['input', 'select', 'textarea'].includes(e.localName);
        let behind = null;
        return ['', 'before', 'after'].map(part => {
            const style = getComputedStyle(e, part && `::${part}`);
            const has = style.backgroundImage !== 'none';
            // Icons can be a colour that is seen through a mask.
            const isMask = !has && style.maskImage.includes('url(');
            if (!has && !isMask || part && ['none', 'normal'].includes(style.content)) return '';
            const [width, height] = part ? [parseFloat(style.width) || 0, parseFloat(style.height) || 0] : [box.width, box.height];
            if (isMask) return width <= 200 && height <= 200 && (part || !(behind ??= isBehind(e, box))) ? 'mask' + part : '';
            if (part && !isLarge(width, height)) return '';
            const kind = kindOf(style, width, height, behind ??= isBehind(e, box), isField);
            return kind ? kind + part : '';
        }).filter(m => m).join(' ');
    };
    // First everything is read and then written, or the engine would have to begin anew each time.
    const judge = () => {
        isWaiting = false;
        if (!dark || sheet.disabled || !sheet.cssRules.length || !dark.css.includes('@MARK@')) return fresh.clear();
        // Editors watch what changes inside of them.
        const all = [...fresh].filter(e => e.isConnected && !e.isContentEditable);
        fresh.clear();
        for (const e of all) if (e.hasAttribute(MARK)) e.removeAttribute(MARK);
        const marks = all.map(marksOf);
        all.forEach((e, i) => {
            judged.add(e);
            if (marks[i]) e.setAttribute(MARK, marks[i]);
        });
    };
    // Right before the next picture. Hidden pages have none, and wait.
    const judgeSoon = () => {
        if (isWaiting || !fresh.size) return;
        isWaiting = true;
        requestAnimationFrame(judge);
    };

    const check = isComplete => {
        if (!dark || !document.body) return;
        // Other styles may have come since. Looking at everything takes time on long pages.
        if (isComplete || styles !== document.styleSheets.length) judged = new WeakSet();
        styles = document.styleSheets.length;
        adoptAll(document);
        if (dark.onlyBright) {
            // Nothing of this is ever seen, unless something changes its colours slowly.
            adopt(document, still);
            sheet.disabled = true;
            sheet.disabled = isDark(isComplete);
            document.documentElement.offsetWidth;
            document.adoptedStyleSheets = document.adoptedStyleSheets.filter(s => s !== still);
        }
        lookSoon();
        judgeSoon();
    };

    // The colour for the space behind the page, or nothing as long as the page is empty. Where the page
    // says nothing, it has to be white, as only then the texts can be read. Otherwise, it is the one of the
    // page, which cannot be seen, but stays until there is something to be seen of the next page.
    const background = () => {
        const root = document.documentElement, body = document.body;
        if (!root || (!body && root.localName === 'html')) return '';
        const of = e => getComputedStyle(e).backgroundColor;
        // That of the body only counts if there is no other.
        const isBare = brightness(of(root), .001) === null && getComputedStyle(root).backgroundImage === 'none';
        const colour = isBare && body ? of(body) : of(root), light = brightness(colour, 1);
        if (light !== null) {
            const values = /^rgb\((\d+), (\d+), (\d+)\)$/.exec(colour)?.slice(1) ?? Array(3).fill(Math.round(Math.min(Math.max(light, 0), 1) * 255));
            return '#' + values.map(v => Number(v).toString(16).padStart(2, '0')).join('');
        }
        if (isForDark()) return '#121212';
        const isEmpty = body?.localName === 'body' && !body.innerText.trim() && !body.querySelector('img,svg,canvas,video,audio,object,embed,iframe,input,button');
        return isEmpty ? '' : '#ffffff';
    };
    let told = '', toldAt = 0, isLookDue = false;
    const look = () => {
        isLookDue = false;
        const now = background();
        if (!now || now === told) return;
        told = now;
        toldAt = performance.now();
        note('background', now);
        // From now on, only something else in these places is likely to change it.
        watch.disconnect();
        for (const e of [document.documentElement, document.body, document.head]) if (e) watch.observe(e, { attributes: true, childList: e === document.head });
    };
    // Just before the next picture, which is after all styles that the page has to wait for. But there are
    // pages that change their colour with each picture.
    const lookSoon = () => {
        if (isLookDue || window !== window.top) return;
        isLookDue = true;
        const wait = told ? toldAt + 200 - performance.now() : 0;
        if (wait > 0) setTimeout(look, wait);
        else requestAnimationFrame(look);
    };
    const watch = new MutationObserver(lookSoon);
    if (window === window.top) {
        watch.observe(document, { childList: true, subtree: true, attributes: true, characterData: true });
        lookSoon();
        // There are no pictures of a page in the background.
        addEventListener('load', look);
        addEventListener('pageshow', e => { if (e.persisted) { told = ''; look(); } });
    }

    // With nothing, the page looks as it wants to.
    const darken = style => {
        dark = style ?? null;
        if (!dark && !sheet) return;
        if (!sheet) {
            sheet = new CSSStyleSheet();
            document.addEventListener('DOMContentLoaded', () => check(false));
            // Some pages only begin to draw themselves then.
            addEventListener('load', () => [0, 300, 1500].forEach(time => setTimeout(check, time, time > 1000)));
            new MutationObserver(records => {
                if (!dark) return;
                if (!sheet.disabled) {
                    for (const { type, target, addedNodes } of records) {
                        if (type === 'attributes') {
                            // A page could change something because of a mark, and so without an end.
                            const n = changes.get(target) ?? 0;
                            changes.set(target, n + 1);
                            if (n < 20) fresh.add(target);
                            continue;
                        }
                        for (const e of addedNodes) {
                            if (e.nodeType !== Node.ELEMENT_NODE) continue;
                            fresh.add(e);
                            if (e.firstElementChild) for (const inside of e.querySelectorAll('*')) fresh.add(inside);
                        }
                    }
                    judgeSoon();
                }
                if (isSearching || records.every(r => r.type === 'attributes')) return;
                isSearching = true;
                setTimeout(() => {
                    isSearching = false;
                    adoptAll(document);
                    // A page can have been dark only because there was nothing yet.
                    if (sheet.disabled) sheet.disabled = isDark(true);
                    lookSoon();
                    judgeSoon();
                }, sheet.disabled ? 50 : 300);
            }).observe(document, { childList: true, subtree: true, attributeFilter: ['class', 'style'] });
        }
        sheet.replaceSync((dark?.css ?? '').replaceAll('@MARK@', MARK));
        sheet.disabled = !dark;
        adopt(document, sheet);
        lookSoon();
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

    // What moves at the moment: `at` is where it is and `to` where it ends, both from left and top, and
    // `speed` is in pixels per millisecond.
    let moving = null, isDue = false;
    const place = (e, [left, top]) => e.scrollTo({ left, top, behavior: 'instant' });
    const placeOf = e => [e.scrollLeft, e.scrollTop];
    const isNear = (a, b, most) => Math.hypot(a[0] - b[0], a[1] - b[1]) <= most;
    // Moves like something that is pulled by a spring and does not swing: it starts and ends softly, and
    // does not stop between two steps while a key is held.
    const moveSoon = () => {
        if (!isDue) requestAnimationFrame(move);
        isDue = true;
    };
    const move = now => {
        const m = moving;
        isDue = false;
        if (!m) return;
        // Something else has moved it, such as the wheel or the page.
        if (!isNear(placeOf(m.target), m.set, 1)) return moving = null;
        const pull = 6.6 / m.ms, time = Math.max(1, Math.min(100, now - (m.last ?? now - 16))), rest = Math.exp(-pull * time);
        m.last = now;
        for (const i of [0, 1]) {
            const away = m.at[i] - m.to[i], turn = m.speed[i] + pull * away;
            m.at[i] = m.to[i] + (away + turn * time) * rest;
            m.speed[i] = (m.speed[i] - pull * turn * time) * rest;
        }
        const isThere = isNear(m.at, m.to, .5) && Math.hypot(...m.speed) < .02;
        place(m.target, isThere ? m.to : m.at);
        m.set = placeOf(m.target);
        if (isThere) return moving = null;
        // Some areas only stay at certain places.
        if (!isNear(m.set, m.at, 2)) { place(m.target, m.to); return moving = null; }
        moveSoon();
    };
    // Goes on from where it is to where `jump` leads, and returns whether that is another place. Nobody sees
    // the jump itself.
    const glide = (target, ms, jump) => {
        const m = moving?.target === target ? moving : null;
        if (moving && !m) { place(moving.target, moving.to); moving = null; }
        const start = placeOf(target);
        const isFree = m && isNear(start, m.set, 1);
        if (isFree) place(target, m.to);
        const before = placeOf(target);
        jump();
        const to = placeOf(target);
        if (ms > 0 && !document.hidden && !isNear(start, to, 1)) {
            place(target, start);
            const isMoving = isFree && moving === m;
            moving = { target, ms, to, at: isMoving ? m.at : start, speed: isMoving ? m.speed : [0, 0], set: placeOf(target), last: isMoving ? m.last : undefined };
            moveSoon();
        } else {
            moving = null;
        }
        return before[0] !== to[0] || before[1] !== to[1];
    };

    // `force`: also if the cursor is in another frame. `ms`: how long it takes.
    const scroll = (where, count, step, force, ms) => {
        const e = active();
        if (!force && (e?.localName === 'iframe' || e?.localName === 'frame' || (depth && !document.hasFocus()))) return false;
        const vertical = !['left', 'right'].includes(where);
        const target = scrollTarget(vertical);
        const view = target === document.scrollingElement ? innerHeight : target.clientHeight;
        const n = count ?? 1;
        const end = target.scrollHeight - view;
        const by = (x, y) => target.scrollBy({ left: x, top: y, behavior: 'instant' });
        const to = y => target.scrollTo({ top: y, behavior: 'instant' });
        // A little of what was there stays visible.
        const page = Math.max(view - 40, view * .8);
        const jump = () => {
            switch (where) {
                case 'up': return by(0, -step * n);
                case 'down': return by(0, step * n);
                case 'left': return by(-step * n, 0);
                case 'right': return by(step * n, 0);
                case 'page-up': return by(0, -page * n);
                case 'page-down': return by(0, page * n);
                case 'half-up': return by(0, -view / 2 * n);
                case 'half-down': return by(0, view / 2 * n);
                case 'top': return to(count === null ? 0 : end * count / 100);
                case 'bottom': return to(count === null ? end : end * count / 100);
            }
            if (where.endsWith('%')) to(end * parseFloat(where) / 100); else by(0, parseFloat(where) * n);
        };
        const hasMoved = glide(target, ms, jump);
        return !depth || force || hasMoved;
    };
    const depth = window === window.top ? 0 : 1;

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

    // The name of a field in one of the formats of the user, such as `field.{name}:{type}`. Values are
    // attributes. If there is none, or one that says nothing, there is no name in this format. How a value
    // is written is explained in language.rs.
    const inBraces = /\{([a-z][a-z0-9.-]*)(?::(?:([^}]?)([<^>]))?(\d*)(?:\.(\d+))?)?\}/gu;
    const written = (text, fill = '', align = '<', width = 0, most = 1000) => {
        const chars = [...text].slice(0, most);
        const free = Math.max(0, width - chars.length);
        const before = align === '<' ? 0 : align === '>' ? free : Math.floor(free / 2);
        return (fill || ' ').repeat(before) + chars.join('') + (fill || ' ').repeat(free - before);
    };
    const nameIn = (format, e, type = typeOf(e)) => {
        let isComplete = true;
        const name = format.replace(inBraces, (_, attribute, ...how) => {
            const found = attribute === 'type' ? type : e.getAttribute(attribute) ?? '';
            isComplete &&= found !== '' && !(attribute === 'autocomplete' && /^(on|off)$/i.test(found));
            return written(found, ...how.slice(0, 4));
        });
        return isComplete ? name : null;
    };
    // The first one that is possible. Some names have another meaning in an entry.
    const nameOf = (formats, e) => formats.map(f => nameIn(f, e)).find(n => n && !['eid', 'type', 'url', 'info'].includes(n));

    // Each name only once.
    const named = (root, formats) => {
        const names = new Map();
        for (const e of inputs(root)) {
            const name = nameOf(formats, e);
            // One of several choices.
            if (!name || (e.type === 'radio' && !e.checked)) continue;
            let key = name;
            for (let n = 2; names.has(key); n++) key = `${name}#${n}`;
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

    const contents = formats => {
        const root = findForm(), all = root ? named(root, formats) : new Map();
        const fields = {}, twins = [];
        let masked = false;
        for (const [key, e] of all) {
            let value = e.type === 'checkbox' ? (e.checked ? e.value : '') : e.value;
            if (e.type === 'password' && isMasked(value)) {
                const other = twin(root, e);
                twins.push(other);
                masked ||= !other;
                value = other?.value;
            }
            if (value) fields[key] = value;
        }
        for (const [key, e] of all) if (twins.includes(e)) delete fields[key];
        return { fields, masked };
    };

    // The field that is meant by a name in an entry.
    const findField = (all, formats, key, value) => {
        const again = /^(.*)#(\d+)$/s.exec(key);
        const names = [[key, 0], ...again && again[2] > 1 ? [[again[1], again[2] - 1]] : []];
        // If only the type is known, this was a field without a name.
        const isVague = f => /\{type[:}]/.test(f) && f.match(inBraces).length === 1;
        const inFormat = f => e => isVague(f) && e.getAttribute('name') ? null : nameIn(f, e, typeOf(e) || 'text');
        // First what it would be called now, and then what it can have been called with other settings,
        // or when the page was a little different.
        for (const nameNow of [e => nameOf(formats, e), ...formats.map(inFormat)]) {
            for (const [name, n] of names) {
                const same = all.filter(e => nameNow(e) === name && (e.type !== 'radio' || e.value === value));
                const nth = same[0]?.type === 'radio' ? 0 : n;
                const e = same.filter(e => !isClosed(e))[nth] ?? same[nth];
                if (e) return e;
            }
        }
        return null;
    };

    // The type in the name of a field. What is in its place can also belong to something else.
    const typeIn = (formats, key) => {
        const plain = text => text.replace(/[^\w\s]/g, '\\$&');
        for (const f of formats.filter(f => f.includes('{type}'))) {
            // Of five groups, the first one is the name.
            const texts = f.split(inBraces).filter((_, i) => i % 6 < 2).map((part, i) => i % 2 === 0 ? plain(part) : part === 'type' ? `(${types.join('|')})` : '.+');
            const found = new RegExp(`^${texts.join('')}(#\\d+)?$`, 's').exec(key);
            if (found) return found[1];
        }
        return '';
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
        const all = inputs(root), jobs = new Map(), missing = [];
        for (const [key, value] of Object.entries(fields)) {
            const e = findField(all, how.names, key, value);
            if (e) jobs.set(e, value);
            else missing.push({ type: typeIn(how.names, key), value });
        }
        // Names of fields change now and then. If there is only one password on both sides, it is
        // clear what belongs to it, and the same for what comes before it.
        const wanted = missing.filter(m => m.type === 'password');
        const passwords = secret(root).filter(e => !isClosed(e) && isVisible(e));
        const known = Object.keys(fields).filter(key => typeIn(how.names, key) === 'password');
        if (wanted.length === 1 && known.length === 1 && passwords.length === 1 && !jobs.has(passwords[0])) {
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
        hints, label, typed, clear, scroll, form, contents, fill, text, setText, selection, address, darken, background,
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
