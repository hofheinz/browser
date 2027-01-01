// Tests core/browser-core/resources/page.js in desktop Chromium, with a simulated app.
//
//     node --test tools/tests/page.test.mjs      (needs `playwright` or `playwright-core`)
import assert from 'node:assert';
import { createRequire } from 'node:module';
import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { after, before, test } from 'node:test';

const require = createRequire(import.meta.url);
const { chromium } = (() => {
    try { return require('playwright'); } catch { return require('playwright-core'); }
})();

const SCRIPT = readFileSync(new URL('../../core/browser-core/resources/page.js', import.meta.url), 'utf8')
    .replaceAll('@BRIDGE@', 'theBridge').replaceAll('@TOKEN@', 'secret').replace('@PART@', 'all').replace('@KEY0@', '1').replace('@KEY1@', '2')
    .replace('@SCRIPTLETS@', () => 'function setX(v){window.x=v} function bad(){throw 1} return {setX,bad};');

let server, browser, origin, other;
const pages = new Map();

before(async () => {
    server = createServer((request, response) => {
        const [type, body, headers] = pages.get(request.url.split('?')[0]) ?? ['text/html', '<!doctype html>'];
        response.writeHead(200, { 'content-type': type, ...headers });
        response.end(body);
    }).listen(0);
    origin = `http://localhost:${server.address().port}`;
    other = `http://127.0.0.1:${server.address().port}`;
    browser = await chromium.launch(process.env.CHROME ? { executablePath: process.env.CHROME } : {});
});

after(async () => {
    await browser.close();
    server.close();
});

const PLAN = { noStorage: false, invert: false, csp: [], calls: [], filter: true, hide: [], style: [], procedural: [], generic: false };

/** Opens a page. `plan` applies to all frames, `known` maps class and ID selectors to filters. */
async function open(html, plan, known = {}, headers = {}) {
    pages.set('/page', ['text/html; charset=utf-8', html, headers]);
    const page = await (await browser.newContext()).newPage();
    page.on('pageerror', e => console.log('page error:', e.message, e.stack?.split('\n')[1]));
    await page.addInitScript(({ plan, known }) => {
        const log = [];
        window.theBridge = {
            frame: (token, href, origin, top) => {
                log.push([token, href, origin, top]);
                return JSON.stringify(plan);
            },
            generic: (token, href, origin, top, found) => {
                const [classes, ids] = JSON.parse(found);
                const names = [...classes.map(c => '.' + c), ...ids.map(i => '#' + i)];
                return JSON.stringify(names.flatMap(n => known[n] ?? []));
            },
            report: (token, json) => log.push(JSON.parse(json)),
            blocked: (token, url) => /blocked/.test(url),
        };
        Object.defineProperty(window, '__log', { value: log });
    }, { plan: { ...PLAN, ...plan }, known });
    await page.addInitScript(SCRIPT);
    await page.goto(origin + '/page');
    return page;
}

const visible = (page, selector) => page.evaluate(s => [...document.querySelectorAll(s)].map(e => getComputedStyle(e).display !== 'none'), selector);
const css = (selector, action) => ({ selector: [{ type: 'css-selector', arg: selector }], ...(action && { action }) });

test('asks once and leaves nothing behind', async () => {
    const page = await open('<!doctype html><script>window.seen=typeof theBridge+Object.keys(window).filter(k=>/bridge/i.test(k))</script>', {});
    assert.equal(await page.evaluate('seen'), 'undefined');
    assert.deepEqual(await page.evaluate('__log'), [['secret', origin + '/page', origin, '']]);
});

test('hides elements, also with invalid selectors in between', async () => {
    const page = await open('<!doctype html><p class=ad>1<p id=b>2<p>3', { hide: ['.ad', ':nonsense(', '}', '#b'], style: ['p{color:rgb(1, 2, 3)}'] });
    assert.deepEqual(await visible(page, 'p'), [false, false, true]);
    assert.equal(await page.evaluate('getComputedStyle(document.querySelector("p:last-child")).color'), 'rgb(1, 2, 3)');
});

test('works under a strict policy of the page', async () => {
    const page = await open('<!doctype html><p class=ad>1', { hide: ['.ad'], calls: [['setX', 'a']] }, {},
        { 'content-security-policy': "default-src 'none'; require-trusted-types-for 'script'; trusted-types 'none'" });
    assert.deepEqual(await visible(page, 'p'), [false]);
    assert.equal(await page.evaluate('window.x'), 'a');
});

test('fetches generic filters for new elements', async () => {
    const page = await open('<!doctype html><p class="x banner">1<p id=promo>2<p class=late>3', { generic: true },
        { '.banner': ['.banner'], '#promo': ['#promo'], '.added': ['div > .added'] });
    await page.waitForTimeout(300);
    assert.deepEqual(await visible(page, 'p'), [false, false, true]);
    await page.evaluate('document.body.insertAdjacentHTML("beforeend","<div><b><i class=added>x</i></b><i class=added>y</i></div>")');
    await page.waitForTimeout(300);
    assert.deepEqual(await visible(page, 'i'), [true, false]);
});

test('inverts colours, except of pictures', async () => {
    const picture = `data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='50' height='50'><rect width='50' height='50' fill='tan'/></svg>`;
    pages.set('/inner', ['text/html', `<!doctype html><body style="margin:0;background:white"><img src="${picture}">`]);
    const page = await open(`<!doctype html><body style="margin:0"><img src="${picture}" style="display:block"><iframe src="/inner" style="border:0;display:block"></iframe>`, { invert: true });
    await page.waitForTimeout(200);
    const colour = async (x, y) => {
        const shot = (await page.screenshot({ clip: { x, y, width: 1, height: 1 } })).toString('base64');
        return page.evaluate(async shot => {
            const image = await createImageBitmap(await (await fetch('data:image/png;base64,' + shot)).blob());
            const context = new OffscreenCanvas(1, 1).getContext('2d');
            context.drawImage(image, 0, 0);
            return [...context.getImageData(0, 0, 1, 1).data].slice(0, 3);
        }, shot);
    };
    const near = (a, b) => assert.ok(a.every((v, i) => Math.abs(v - b[i]) < 30), `${a} is not ${b}`);
    // The page itself, below the content, and a frame are dark; pictures are as before.
    near(await colour(200, 20), [0, 0, 0]);
    near(await colour(200, 500), [0, 0, 0]);
    near(await colour(20, 20), [210, 180, 140]);
    near(await colour(200, 70), [0, 0, 0]);
    near(await colour(20, 70), [210, 180, 140]);
});

test('survives pages that replace the style sheets', async () => {
    const page = await open('<!doctype html><p class=ad>1<script>document.adoptedStyleSheets=[]</script>', { hide: ['.ad'] });
    await page.waitForTimeout(200);
    assert.deepEqual(await visible(page, 'p'), [false]);
});

test('hides blocked images and frames', async () => {
    const page = await open('<!doctype html><img src=/blocked.png><img src=/broken.png><iframe src=/blocked></iframe><iframe src=/fine></iframe>', {});
    await page.waitForTimeout(200);
    assert.deepEqual(await visible(page, 'img,iframe'), [false, true, false, true]);
});

test('scriptlets run before the page, and errors do not stop others', async () => {
    const page = await open('<!doctype html><script>window.saw=window.x</script>', { calls: [['bad'], ['unknown'], ['setX', 'v']] });
    assert.equal(await page.evaluate('saw'), 'v');
});

test('policies in documents that are not HTML', async () => {
    const xhtml = 'xmlns="http://www.w3.org/1999/xhtml"';
    const script = `<script ${xhtml}>document.documentElement.setAttribute('ran','')</script>`;
    for (const [type, body] of [
        ['application/xhtml+xml', `<html ${xhtml}><head><title>x</title></head><body>${script}</body></html>`],
        ['application/xml', `<feed><title>x</title>${script}</feed>`],
        ['text/xml', `<?xml version="1.0"?><!-- c --><html>${script}</html>`],
        ['image/svg+xml', `<svg xmlns="http://www.w3.org/2000/svg"><script>document.documentElement.setAttribute('ran','')</script><rect/></svg>`],
    ]) {
        for (const csp of [[], ["script-src *"]]) {
            pages.set('/xml', [type, body]);
            const page = await open('<!doctype html>', { csp });
            await page.goto(origin + '/xml');
            assert.equal(await page.evaluate('document.documentElement.hasAttribute("ran")'), !csp.length, `${type} ${csp}`);
            assert.match(body, new RegExp('<' + await page.evaluate('document.documentElement.localName')));
        }
    }
});

test('workers in frames have no storage', async () => {
    const look = `
        const all = [typeof indexedDB, typeof caches, typeof navigator.storage, typeof navigator.storageBuckets, typeof Worker];
        for (let o = self; o; o = Object.getPrototypeOf(o)) if (Object.getOwnPropertyDescriptor(o, 'indexedDB')?.get) all.push('getter');`;
    pages.set('/w/worker.js', ['text/javascript', `${look} importScripts('part.js'); fetch('data.txt').then(r => r.text()).then(t => postMessage([...all, part, t]))`]);
    pages.set('/w/plain.js', ['text/javascript', `${look} postMessage(all)`]);
    pages.set('/w/part.js', ['text/javascript', 'var part = "part"']);
    pages.set('/w/data.txt', ['text/plain', 'data']);
    const page = await open('<!doctype html>', { noStorage: true, csp: ['worker-src blob:'] });
    const ask = code => page.evaluate(`new Promise(r=>{try{const w=${code};w.onmessage=e=>r(e.data.join());w.onerror=e=>r('error '+e.message)}catch(e){r(e.name)}})`);
    const none = 'undefined,undefined,undefined,undefined,undefined';
    assert.equal(await ask("new Worker('/w/worker.js')"), none + ',part,data');
    const own = JSON.stringify(`${look} postMessage(all)`);
    assert.equal(await ask(`(()=>{const u=URL.createObjectURL(new Blob([${own}]));const w=new Worker(u);URL.revokeObjectURL(u);return w})()`), none);
    assert.equal(await ask(`new Worker(URL.createObjectURL(new Blob([${own}],{type:'text/javascript'})),{type:'module'})`), none);
    assert.equal(await ask("new Worker('/w/worker.js',{type:'module'})"), 'SecurityError');
    // Nothing leads to the original.
    assert.equal(await page.evaluate("Object.getPrototypeOf(Worker) === Function.prototype && Worker.prototype.constructor === Worker"), true);
    assert.equal(await ask("new (class Mine extends Worker { get mine() { return 1 } })('/w/worker.js')"), none + ',part,data');
    assert.deepEqual(await page.evaluate("[typeof SharedWorker, typeof navigator.storageBuckets, typeof sharedStorage, new Worker('/w/worker.js') instanceof Worker]"), ['undefined', 'undefined', 'undefined', true]);

    const strict = await open('<!doctype html>', { noStorage: true, csp: ['worker-src blob:'] }, {}, { 'content-security-policy': "require-trusted-types-for 'script'" });
    assert.equal(await strict.evaluate(`new Promise(r => {
        const w = new Worker(trustedTypes.createPolicy('p', { createScriptURL: u => u }).createScriptURL('/w/plain.js'));
        w.onmessage = e => r(e.data.join()); w.onerror = e => r('error ' + e.message);
    })`), none);
    assert.equal(await strict.evaluate("(() => { try { new Worker('/w/plain.js') } catch (e) { return e.name } })()"), 'TypeError');
});

test('policies', async () => {
    pages.set('/own.js', ['text/javascript', 'window.own=1']);
    const page = await open('<!doctype html><script>window.inline=1</script><script src=/own.js></script>',
        { csp: ["script-src *", "worker-src 'none'"] });
    await page.waitForTimeout(100);
    assert.deepEqual(await page.evaluate('[typeof window.inline,window.own,document.querySelectorAll("meta").length,document.head.innerHTML.length>0]'), ['undefined', 1, 0, true]);
    const log = await page.evaluate('__log');
    assert.deepEqual(log[1], { url: 'inline', directive: 'script-src-elem', frame: origin + '/page' });
    assert.equal(await page.evaluate("new Promise(r=>{try{const w=new Worker('/own.js');w.onerror=()=>r('blocked')}catch{r('blocked')}})"), 'blocked');
    // The page still has exactly one head, and quirks mode is not affected.
    assert.deepEqual(await page.evaluate('[document.querySelectorAll("head").length,document.compatMode]'), [1, 'CSS1Compat']);
});

test('storage', async () => {
    pages.set('/frame', ['text/html', '<!doctype html><script>let r;try{localStorage.x;r="open"}catch(e){r=e.name}parent.postMessage(r,"*")</script>']);
    const page = await open(`<!doctype html><script>
        const look = f => { try { return f() } catch (e) { return e.name } };
        window.r = [look(() => localStorage), look(() => window.sessionStorage), typeof indexedDB, typeof caches, 'cookieStore' in window && typeof cookieStore,
            look(() => Object.getOwnPropertyDescriptor(Window.prototype, 'localStorage')?.get.call(window) ?? 'none'), document.cookie === ''];
        onmessage = e => r.push(e.data);
        const f = document.createElement('iframe'); document.documentElement.append(f);
        r.push(look(() => f.contentWindow.localStorage));
        navigator.serviceWorker.register('/own.js').catch(e => r.push('sw ' + e.name));
        </script><iframe src="${other}/frame"></iframe>`, { noStorage: true });
    await page.waitForTimeout(500);
    const r = await page.evaluate('r.map(String)');
    assert.deepEqual(r.slice(0, 5), ['SecurityError', 'SecurityError', 'undefined', 'undefined', 'undefined']);
    assert.ok(['none', 'SecurityError'].includes(r[5]), r[5]);
    assert.deepEqual(r.slice(6).sort(), ['SecurityError', 'SecurityError', 'sw SecurityError', 'true'].sort());
});

test('storage in frames where the script does not run', async () => {
    // In WebView, unlike here, empty frames do not get the script. Simulate that.
    const only = SCRIPT.replace('const bridge =', "if (location.href === 'about:blank' && self !== self.parent) return; const bridge =");
    pages.set('/page', ['text/html', `<!doctype html><script>
        const look = f => { try { f(); return 'open' } catch (e) { return e.name } };
        const f = document.createElement('iframe'); document.documentElement.append(f);
        window.r = [look(() => f.contentWindow.localStorage.x), look(() => f.contentDocument.defaultView.sessionStorage.x), typeof f.contentWindow.indexedDB];
        const g = f.contentDocument.createElement('iframe'); f.contentDocument.documentElement.append(g);
        r.push(look(() => g.contentWindow.localStorage.x), f.contentWindow === f.contentWindow, f.contentDocument instanceof f.contentWindow.Document);
        </script><iframe src="${other}/own.js"></iframe>`]);
    const page = await (await browser.newContext()).newPage();
    await page.addInitScript(plan => { window.theBridge = { frame: () => JSON.stringify(plan), generic: () => '[]', report() { }, blocked() { } }; }, { ...PLAN, noStorage: true });
    await page.addInitScript(only);
    await page.goto(origin + '/page');
    assert.deepEqual(await page.evaluate('r'), ['SecurityError', 'SecurityError', 'undefined', 'SecurityError', true, true]);
    await page.waitForTimeout(200);
    // Access to frames of other origins still behaves as usual.
    assert.equal(await page.evaluate("(() => { const w = document.querySelector('iframe[src]').contentWindow; try { w.location.href; return 'open' } catch (e) { return e.name + typeof w.postMessage } })()"), 'SecurityErrorfunction');
});

test('procedural filters', async () => {
    const op = (type, arg) => ({ type, arg });
    const html = `<!doctype html><style>.pos{position:fixed}.pre::before{content:"Ad"}</style>
        <div id=a><section><span>Sponsored</span></section></div><div id=b><section><span>News</span></section></div>
        <div id=c class="pos k1 k2" onclick=x data-ad=77></div><div id=d class=pre></div><div id=e><u>1</u><i>2</i></div><div id=f>long text</div>`;
    const page = await open(html, { procedural: [
        { selector: [op('css-selector', 'span'), op('has-text', '/^sponsored$/i'), op('upward', '2')] },
        { selector: [op('css-selector', '#c'), op('matches-css', 'position: fixed')], action: op('style', 'color: rgb(9, 9, 9) !important') },
        { selector: [op('css-selector', '#c'), op('matches-attr', '"data-ad"="/^7+$/"')], action: op('remove-attr', 'onclick') },
        css('#c', op('remove-class', '/^k/')),
        { selector: [op('css-selector', '#d'), op('matches-css-before', 'content: /Ad/')] },
        { selector: [op('css-selector', 'u'), op('css-selector', ' + i')], action: { type: 'remove' } },
        { selector: [op('css-selector', '#f'), op('min-text-length', '5')] },
        { selector: [op('xpath', '//div[@id="b"]//span')], action: op('style', 'color: rgb(8, 8, 8)') },
        { selector: [op('css-selector', '#b'), op('matches-path', '/other')] },
        { selector: [op('css-selector', '#e'), op('css-selector', '.never')] },
        { selector: [op('css-selector', '#e'), op('unknown', '')] },
    ] });
    await page.waitForTimeout(300);
    assert.deepEqual(await visible(page, 'div'), [false, true, true, false, true, false]);
    assert.deepEqual(await page.evaluate(`[getComputedStyle(c).color, c.getAttribute('onclick'), c.className, !!document.querySelector('i'), getComputedStyle(document.querySelector('#b span')).color]`),
        ['rgb(9, 9, 9)', null, 'pos', false, 'rgb(8, 8, 8)']);
    // Elements that appear later.
    await page.evaluate('document.body.insertAdjacentHTML("beforeend","<div id=g><section><span>Sponsored</span></section></div>")');
    await page.waitForTimeout(400);
    assert.deepEqual(await visible(page, '#g'), [false]);
});

test('nothing happens on trusted pages', async () => {
    const page = await open('<!doctype html><p class=ad>1', { filter: false, hide: ['.ad'] });
    assert.deepEqual(await visible(page, 'p'), [true]);
    assert.equal(await page.evaluate('document.adoptedStyleSheets.length'), 0);
});
