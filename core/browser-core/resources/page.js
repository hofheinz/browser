// Runs at the start of every document in every frame, before any script of the page.
//
// The app fills in the names between @ signs. It is one fixed script because WebView does not
// reliably apply scripts that are registered while a page is already loading. What to do in this
// frame, the script asks the app synchronously.
//
// Page scripts share the global object with this one. Whatever is needed later is therefore
// captured now, and nothing is left behind on `window`.
(() => {
const scriptlets = () => {
@SCRIPTLETS@
};
(() => {
    'use strict';
    const bridge = window['@BRIDGE@'];
    delete window['@BRIDGE@'];
    if (!bridge) return;
    const frame = bridge.frame.bind(bridge, '@TOKEN@');
    const generic = bridge.generic.bind(bridge, '@TOKEN@');
    const report = bridge.report.bind(bridge, '@TOKEN@');
    const blocked = bridge.blocked.bind(bridge, '@TOKEN@');
    const { parse, stringify } = JSON;

    const ancestors = location.ancestorOrigins;
    const depth = ancestors ? ancestors.length : 0;
    const href = location.href, origin = self.origin;
    const top = depth ? ancestors[depth - 1] : '';
    let plan;
    try {
        plan = parse(frame(href, origin, top));
    } catch {
        return;
    }

    if (plan.noStorage) denyStorage();
    addPolicies(plan.csp);
    if (plan.calls.length) runScriptlets(plan.calls);
    if (plan.invert) invert();
    if (plan.filter) {
        hideElements();
        hideBlocked();
    }

    // The page behaves as if the user had blocked storage in Chrome: access throws.
    function denyStorage() {
        const define = (object, name, descriptor) => {
            try {
                Object.defineProperty(object, name, { configurable: false, enumerable: true, ...descriptor });
            } catch { }
        };
        const done = new WeakSet();
        const patch = target => {
            if (done.has(target)) return;
            done.add(target);
            const error = () => new target.DOMException('Access is denied for this document.', 'SecurityError');
            const deny = () => { throw error(); };
            const reject = () => Promise.reject(error());
            for (const name of ['localStorage', 'sessionStorage']) define(target, name, { get: deny });
            for (const name of ['indexedDB', 'caches', 'cookieStore']) define(target, name, { get: () => undefined });
            if (target.StorageManager) define(target.StorageManager.prototype, 'getDirectory', { value: reject });
            if (target.ServiceWorkerContainer) define(target.ServiceWorkerContainer.prototype, 'register', { value: reject });
            // This script does not run in frames that are still empty, but the page can use them.
            for (const type of ['HTMLIFrameElement', 'HTMLObjectElement']) {
                const prototype = target[type].prototype;
                for (const name of ['contentWindow', 'contentDocument']) {
                    const get = Object.getOwnPropertyDescriptor(prototype, name).get;
                    define(prototype, name, {
                        get() {
                            const found = get.call(this);
                            try {
                                const inner = name === 'contentWindow' ? found : found?.defaultView;
                                if (inner?.document) patch(inner);
                            } catch { }
                            return found;
                        },
                    });
                }
            }
        };
        patch(window);
    }

    // Policies in <meta> elements apply from now on, also after the elements are removed. They have
    // to be in a <head>.
    function addPolicies(policies) {
        if (!policies.length) return;
        const ours = new Set(policies);
        document.addEventListener('securitypolicyviolation', event => {
            if (!event.isTrusted || !ours.has(event.originalPolicy)) return;
            report(stringify({ url: event.blockedURI, directive: event.effectiveDirective, frame: href }));
        }, true);
        const add = () => {
            const root = document.documentElement;
            if (!root) return false;
            const head = document.createElement('head');
            for (const policy of policies) {
                const meta = document.createElement('meta');
                meta.httpEquiv = 'Content-Security-Policy';
                meta.content = policy;
                head.append(meta);
            }
            root.prepend(head);
            head.remove();
            return true;
        };
        if (add()) return;
        const observer = new MutationObserver(() => { if (add()) observer.disconnect(); });
        observer.observe(document, { childList: true });
    }

    function runScriptlets(calls) {
        const all = scriptlets();
        for (const [name, ...args] of calls) {
            try {
                all[name](...args);
            } catch { }
        }
    }

    // Adds a style sheet of our own, or adds it again if the page has removed it.
    function attach(sheet) {
        const sheets = document.adoptedStyleSheets;
        if (!sheets.includes(sheet)) document.adoptedStyleSheets = [...sheets, sheet];
    }

    // Light becomes dark, but colours stay similar. Pictures are inverted twice, which only changes
    // very bright colours. Frames are inverted together with the page, so that only the pictures in
    // them need something.
    function invert() {
        const sheet = new CSSStyleSheet();
        const filter = '{filter:invert(1) hue-rotate(180deg)!important}';
        sheet.insertRule('img,video,image' + filter);
        if (!depth) {
            sheet.insertRule(':root' + filter);
            sheet.insertRule(':where(:root){background-color:#fff}');
        }
        attach(sheet);
        document.addEventListener('DOMContentLoaded', () => attach(sheet));
        addEventListener('load', () => attach(sheet));
    }

    // Images and frames that were not loaded leave no empty space.
    function hideBlocked() {
        const check = event => {
            const element = event.target;
            const type = element?.localName;
            // Frames never report errors.
            if (type !== (event.type === 'error' ? 'img' : 'iframe')) return;
            const url = type === 'img' ? element.currentSrc : element.src;
            if (/^https?:/.test(url) && blocked(url)) element.style.setProperty('display', 'none', 'important');
        };
        document.addEventListener('error', check, true);
        document.addEventListener('load', check, true);
    }

    function hideElements() {
        const sheet = new CSSStyleSheet();
        const hide = selector => selector + '{display:none!important}';
        const add = rule => {
            try {
                sheet.insertRule(rule);
            } catch { }
        };
        const initial = [...plan.hide.map(hide), ...plan.style];
        sheet.replaceSync(initial.join('\n'));
        if (sheet.cssRules.length !== initial.length) {
            // An invalid rule can take others with it.
            sheet.replaceSync('');
            initial.forEach(add);
        }
        attach(sheet);

        const procedural = plan.procedural.map(compile).filter(f => f);
        const seen = new Set();
        let added = [];
        let scheduled = false;
        let slowness = 0;

        const work = () => {
            scheduled = false;
            attach(sheet);
            const roots = added;
            added = [];
            if (plan.generic) findGeneric(roots);
            if (procedural.length) {
                const start = performance.now();
                for (const f of procedural) f();
                // Expensive filters on a page that changes all the time must not block it.
                slowness = Math.min((performance.now() - start) * 10, 2000);
            }
        };
        const schedule = () => {
            if (scheduled) return;
            scheduled = true;
            setTimeout(work, Math.max(slowness, 50));
        };

        // Filters for classes and IDs are numerous. Only those that occur in the page are fetched.
        const findGeneric = roots => {
            const classes = [], ids = [];
            const look = element => {
                const id = element.id;
                if (typeof id === 'string' && id && !seen.has('#' + id)) {
                    seen.add('#' + id);
                    ids.push(id);
                }
                for (const name of element.classList) {
                    if (!seen.has('.' + name)) {
                        seen.add('.' + name);
                        classes.push(name);
                    }
                }
            };
            for (const root of roots) {
                look(root);
                for (const element of root.querySelectorAll('[class],[id]')) look(element);
            }
            if (!classes.length && !ids.length) return;
            const found = parse(generic(href, origin, top, stringify([classes, ids])));
            for (const selector of found) add(hide(selector));
        };

        new MutationObserver(mutations => {
            for (const m of mutations) {
                for (const node of m.addedNodes) if (node.nodeType === 1) added.push(node);
            }
            if (added.length) schedule();
        }).observe(document, { childList: true, subtree: true });
        document.addEventListener('DOMContentLoaded', schedule);
        addEventListener('load', schedule);
        if (document.documentElement) {
            added.push(document.documentElement);
            schedule();
        }

        function styled(declarations) {
            const name = 'x' + Math.random().toString(36).slice(2);
            add(`[${name}]{${declarations}}`);
            return name;
        }

        // Translates a filter like `div:has-text(ad):upward(2)` to a function that applies it.
        function compile({ selector, action }) {
            const steps = selector.map(step);
            if (steps.includes(null)) return null;
            const apply = perform(action);
            if (!apply) return null;
            return () => {
                let nodes = null;
                try {
                    for (const next of steps) {
                        nodes = next(nodes);
                        if (!nodes.length) break;
                    }
                } catch {
                    return;
                }
                for (const node of new Set(nodes)) if (node.nodeType === 1) apply(node);
            };
        }

        function perform(action) {
            switch (action?.type) {
                case undefined: {
                    const name = styled('display:none!important');
                    return node => node.setAttribute(name, '');
                }
                case 'style': {
                    const name = styled(action.arg);
                    return node => node.setAttribute(name, '');
                }
                case 'remove': return node => node.remove();
                case 'remove-attr': {
                    const matches = pattern(action.arg);
                    return node => {
                        for (const name of node.getAttributeNames()) if (matches(name)) node.removeAttribute(name);
                    };
                }
                case 'remove-class': {
                    const matches = pattern(action.arg);
                    return node => {
                        for (const name of [...node.classList]) if (matches(name)) node.classList.remove(name);
                    };
                }
            }
            return null;
        }

        // `nodes` is null at the start of a filter, which means the whole document.
        function step({ type, arg }) {
            const all = nodes => nodes ?? [...document.querySelectorAll('*')];
            const filter = test => nodes => all(nodes).filter(test);
            switch (type) {
                case 'css-selector': {
                    // After the first step, a selector continues from the nodes found so far.
                    const relative = /^\s*[>+~]/.test(arg) || /^\s/.test(arg);
                    return nodes => {
                        if (!nodes) return [...document.querySelectorAll(arg)];
                        return nodes.flatMap(n => relative ? siblings(n, arg) : n.matches(arg) ? [n] : []);
                    };
                }
                case 'has-text': {
                    const matches = pattern(arg, true);
                    return filter(n => matches(n.textContent));
                }
                case 'min-text-length': return filter(n => n.textContent.length >= Number(arg));
                case 'upward': {
                    const levels = Number(arg);
                    return nodes => all(nodes).map(n => {
                        if (!levels) return n.parentElement?.closest(arg);
                        for (let i = 0; i < levels && n; i++) n = n.parentElement;
                        return n;
                    }).filter(n => n);
                }
                case 'xpath': {
                    const expression = document.createExpression(arg, null);
                    return nodes => (nodes ?? [document]).flatMap(n => {
                        const result = expression.evaluate(n, XPathResult.UNORDERED_NODE_SNAPSHOT_TYPE, null);
                        return Array.from({ length: result.snapshotLength }, (_, i) => result.snapshotItem(i));
                    });
                }
                case 'matches-css': return filter(css_(arg, null));
                case 'matches-css-before': return filter(css_(arg, '::before'));
                case 'matches-css-after': return filter(css_(arg, '::after'));
                case 'matches-attr': {
                    const [name, value] = splitArgument(arg, '=');
                    const names = pattern(name), values = value === undefined ? () => true : pattern(value);
                    return filter(n => n.getAttributeNames().some(a => names(a) && values(n.getAttribute(a))));
                }
                case 'matches-path': {
                    const matches = pattern(arg, true);
                    return nodes => matches(location.pathname + location.search) ? all(nodes) : [];
                }
            }
            return null;
        }

        function siblings(node, selector) {
            const parent = node.parentElement;
            const position = parent ? [...parent.children].indexOf(node) + 1 : 1;
            return [...(parent ?? node).querySelectorAll(`:scope${parent ? ` > :nth-child(${position})` : ''}${selector}`)];
        }

        function css_(arg, pseudo) {
            const [name, value] = splitArgument(arg, ':');
            const matches = pattern(value.trim(), false);
            return node => {
                const style = getComputedStyle(node, pseudo);
                return style && matches(style.getPropertyValue(name.trim()) || style[name.trim()] || '');
            };
        }

        function splitArgument(text, separator) {
            const at = text.indexOf(separator);
            return at < 0 ? [text, undefined] : [unquote(text.slice(0, at)), unquote(text.slice(at + 1))];
        }

        function unquote(text) {
            const m = /^\s*(["'])(.*)\1\s*$/s.exec(text);
            return m ? m[2] : text;
        }

        // `/regular expression/flags`, or text that has to be equal (or contained, for `part`).
        function pattern(text, part = false) {
            text = unquote(text);
            const m = /^\/(.+)\/([imu]*)$/s.exec(text);
            if (m) {
                const expression = new RegExp(m[1], m[2]);
                return value => expression.test(value);
            }
            return part ? value => value.includes(text) : value => value === text;
        }
    }
})();
})();
