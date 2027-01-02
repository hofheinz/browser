//! The whole program with the real engine, driven by commands through its socket, and a server that
//! remembers what was asked of it. Needs a normal user, and a screen or QT_QPA_PLATFORM=offscreen:
//!
//! ```sh
//! QT_QPA_PLATFORM=offscreen cargo test --test engine -- --ignored
//! ```
#![cfg(feature = "qt")]

use browser_manual::PROGRAM;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ---- Server ----

#[derive(Clone, Debug)]
struct Asked {
    path: String,
    headers: HashMap<String, String>,
}

#[derive(Clone)]
struct Server {
    port: u16,
    asked: Arc<Mutex<Vec<Asked>>>,
}

fn page(path: &str, a: &Asked, port: u16) -> Option<String> {
    Some(match path {
        "/" => "<title>Home</title><p>some text to find, and text again</p><a id=l href=/second>second</a><p style=height:5000px>".into(),
        "/second" => "<title>Second</title><a href=\"browser:help\">own</a> <a href=\"file:///etc/passwd\">file</a>".into(),
        "/script" => "<title>no script</title><script>document.title='script'</script>".into(),
        "/content" => format!("<title>Content</title><div class=ad>x</div><div class=ok>y</div><iframe src=//b.localhost:{port}/framed></iframe><img src=/ad.png><img src=/good.png>\
            <script src=/ad.js></script><script>document.title='Content ' + (window.ad ?? 'none'); addEventListener('message', e => window.told = e.data)</script>"),
        "/links" => format!("<title>Links</title><a href=/second>one</a><script>addEventListener('message', e => document.title = 'inside ' + e.data)</script><button onclick=\"document.title='trusted ' + event.isTrusted\">b</button><input name=t>\
            <iframe src=http://b.localhost:{port}/inner></iframe>"),
        "/others" => format!("<title>own</title><script>addEventListener('message', e => document.title += e.data)</script>\
            <script src=//b.localhost:{port}/other.js></script><iframe src=//b.localhost:{port}/other></iframe>"),
        "/other" => "<title>Other</title><script>top.postMessage(' frame', '*')</script>".into(),
        "/framed" => "<title>Framed</title><div class=ad>x</div><script>setTimeout(() => top.postMessage([window.tested, getComputedStyle(document.querySelector('div')).display].join(), '*'), 200)</script>".into(),
        "/inner" => "<title>Inner</title><a href=/second target=_top>in the frame</a><input oninput=\"top.postMessage(value, '*')\">".into(),
        "/form" => "<title>Form</title><input name=q type=search><form><input name=token type=hidden value=s3cret><input name=user><input type=password name=pw oninput=\"document.title='typed ' + value\">\
            <input type=checkbox name=stay value=yes><select name=lang><option>de<option>en</select><textarea name=more></textarea><input type=submit name=go></form>".into(),
        "/strange" => STRANGE.into(),
        "/fields" => FIELDS.into(),
        "/bright" => "<title>Bright</title><style>body { background: white } #p { color: black !important; background: #eee !important }</style>\
            <p id=p>text</p><div id=own></div><div role=switch><i style=background:red></i></div><a href=/never>link</a>\
            <script>own.attachShadow({ mode: 'open' }).innerHTML = '<style>b { color: black }</style><b>inside</b>'</script>".into(),
        "/backgrounds" => "<title>Backgrounds</title><style>
            #wide { background: url(/p) } #cover { background: url(/p) 0 0 / cover no-repeat; width: 150px } #light { background: linear-gradient(#fff, #eee) }
            #dark { background: linear-gradient(#333, #111) } #icon { background: url(/p) no-repeat; padding-left: 20px } #photo { background: url(/p); width: 150px; height: 60px }
            #logo { background: url(/p); width: 150px; height: 60px; text-indent: -9999px; overflow: hidden } #line { background: linear-gradient(red, red) 0 100% / 100% 2px no-repeat }
            #both { background: linear-gradient(transparent, #000c), url('/p,(') } #mask { background: red; mask: url(/p); width: 20px; height: 20px }
            #before { position: relative; height: 50px } #before::before { content: ''; position: absolute; inset: 0; background: linear-gradient(#fff, #eee) }</style>
            <div id=wide>x</div><div id=cover><b>x</b></div><div id=light>x</div><div id=dark>x</div><a id=icon>x</a><div id=photo></div><div id=logo>x</div><span id=line>x</span>
            <div id=both>x</div><div id=mask></div><div id=before>x</div><select id=field style='background: url(/p) no-repeat; width: 400px; height: 50px'></select>
            <p contenteditable id=editor><span style='background: url(/p)'>x</span>".into(),
        // More classes than fit into a small message.
        "/classes" => format!("<title>Classes</title>{}<p id=last class='other ad'>x</p>", (0..60_000).map(|i| format!("<i class=number-of-a-class-{i}></i>")).collect::<String>()),
        "/night" => "<title>Night</title><style>body { background: #112 } p { color: #eee }</style><p>text".into(),
        // Nothing but a dark background at first.
        "/late" => "<title>Late</title><style>body { background: #112 } main { background: #eee; height: 100vh }</style><body><script>\
            setTimeout(() => document.body.innerHTML = '<main><p>text</main>', 2000)</script>".into(),
        "/strange-frame" => format!("<title>Around</title><iframe src=http://b.localhost:{port}/strange width=600 height=400></iframe><script>addEventListener('message', e => document.title = e.data)</script>"),
        "/store" => "<title>Store</title><script>
            const open = indexedDB.open('d'); open.onupgradeneeded = () => open.result.createObjectStore('s');
            open.onsuccess = () => { const s = open.result.transaction('s', 'readwrite').objectStore('s'), old = s.get('k');
                old.onsuccess = () => { s.put(1, 'k'); document.title = `cookie=${document.cookie} local=${localStorage.x} indexed=${old.result}`;
                    document.cookie = 'c=1; max-age=9999'; localStorage.x = 1; }; };</script>".into(),
        "/set" => "<script>document.cookie = 'x=1; max-age=9999'; document.cookie = 'y=2; max-age=9999; path=/'; document.title = 'Set'</script>".into(),
        "/cookies" => "<script>document.title = 'cookies ' + (document.cookie || 'none')</script>".into(),
        "/third" => format!("<title>Third</title><iframe src=http://b.localhost:{port}/store></iframe><script>addEventListener('message', e => document.title = e.data)</script>"),
        "/ask" => "<title>Ask</title><script>setTimeout(() => { const n = prompt('Name?', 'x'); document.title = n + confirm('Sure?') })</script>".into(),
        "/where" => "<title>Where</title><script>navigator.geolocation.getCurrentPosition(() => document.title = 'yes', e => document.title = 'error ' + e.code)</script>".into(),
        "/popup" => "<title>Popup</title><script>setTimeout(() => document.title = window.open('/second') ? 'opened' : 'refused')</script><a href=/second target=_blank>new</a>".into(),
        "/busy" => "<title>Busy</title><a href=http://third.example/old>x</a><img src=/slow>".into(),
        "/old" => "<title>Old</title>".into(),
        "/edit" => "<title>Edit</title><textarea id=t autofocus>before</textarea>".into(),
        "/csp" => "<title>Strict</title><a href=/second>x</a>".into(),
        // Changes what scripts use in a frame before its document is there.
        "/trick" => "<title>Trick</title><body><script>
            const frame = document.createElement('iframe'); frame.src = '/second'; document.body.append(frame);
            const inner = frame.contentWindow, seen = inner.seen = [];
            for (const [object, name] of [[inner.EventTarget.prototype, 'addEventListener'], [inner.EventTarget.prototype, 'dispatchEvent'], [inner.JSON, 'parse'], [inner.Object, 'defineProperty']]) {
                const old = object[name];
                object[name] = function (...all) { seen.push(name + ' ' + all.map(a => a?.type ?? String(a)).join()); return old.apply(this, all); };
            }
            frame.onload = () => document.title = 'seen ' + frame.contentWindow.seen?.join('|');</script>".into(),
        "/fetch" => "<title>Fetch</title><script>(async () => {
            const url = (await fetch('/ad.js')).url, [scheme] = url.split(':');
            const others = [scheme + ':ask', scheme + ':', scheme + ':' + '0'.repeat(32), 'x:ask'].map(u => fetch(u, { method: 'POST', body: '[]' }).then(r => u, () => 'no'));
            const requests = performance.getEntries().map(e => e.name).filter(n => n.includes(':') && !n.startsWith('http'));
            document.title = JSON.stringify([url, await Promise.all(others), requests]);
            })()</script>".into(),
        "/picture" => "<title>Picture</title><svg width=300 height=100><a href='--script=/tmp/x.lua'><text y=50 font-size=50>link</text></a></svg>".into(),
        "/who" => format!("<title>{}</title>", a.headers.get("user-agent")?),
        _ => return None,
    })
}

/// Fields for which it is not enough to have a value. `state()` is what the page believes.
/// All ways to have a name or none.
const FIELDS: &str = r#"<title>Fields</title><form>
<input name=user id=a1 type=text autocomplete=username>
<input name="" id=mail type=email>
<input id=plain autocomplete=off>
<input name=twice id=b1 type=text><input name=twice id=b2 type=text>
<input type=tel><input type=tel>
<input name=pw id=c1 type=password autocomplete=current-password>
<input id=pin type=password>
<select id=lang><option value=""></option><option value=de>German</option></select>
<textarea name=more></textarea>
<input id=stay type=checkbox value=yes>
<input name=size type=radio value=s><input name=size type=radio value=l>
<input name=url id="web:site">
<input name="a#2:b" id="$&">
</form>"#;

const STRANGE: &str = r#"<title>Strange</title><form onsubmit="return false">
<input name=user>
<input name=late disabled>
<input name=locked readonly onfocus="this.removeAttribute('readonly')">
<input name=own>
<input name=phone>
<input name=upper>
<input name=short maxlength=3>
<input name=refused>
<span><input id=pw type=password><input id=pw style="display:none"></span>
<button disabled>go</button></form><script>
const $ = name => document.querySelector(`[name=${name}]`), model = { user: '', own: '', password: '', left: [], changes: 0 };
// Allows the next one only after this one.
$('user').oninput = e => { model.user = e.target.value; setTimeout(() => $('late').disabled = false, 50); };
// Does not let the browser write anything.
$('own').onkeydown = e => { e.preventDefault(); model.own = (e.keyCode === 8 ? '' : model.own + e.key); e.target.value = model.own; };
$('phone').oninput = e => e.target.value = e.target.value.replace(/\D/g, '').replace(/(\d\d\d)(?=\d)/g, '$1 ');
$('upper').oninput = e => e.target.value = e.target.value.toUpperCase();
$('refused').onbeforeinput = e => e.preventDefault();
// Shows stars, and only looks at the last letter. Keys that could have moved the cursor start again.
const [stars, hidden] = document.querySelectorAll('#pw'), set = text => { model.password = hidden.value = text; stars.value = '*'.repeat(text.length); document.querySelector('button').disabled = !text; };
stars.oninput = () => set(stars.value.length > model.password.length ? model.password + stars.value.at(-1) : model.password.slice(0, -1));
stars.onfocus = stars.onmousedown = () => set('');
stars.onkeyup = e => { if ([8, 9, 37, 38, 39, 40, 46].includes(e.keyCode)) set(''); };
addEventListener('focusout', e => model.left.push(e.target.name || e.target.id));
addEventListener('change', () => model.changes++);
window.state = () => [model.user, $('late').value, $('locked').value, model.own, $('phone').value, $('upper').value, $('short').value, $('refused').value, model.password, document.querySelector('button').disabled];
addEventListener('message', e => document.title = e.data);
setInterval(() => top.postMessage(JSON.stringify(window.state()), '*'), 100);
</script>"#;

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Self { port: listener.local_addr().unwrap().port(), asked: Arc::default() };
        let s = server.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let s = s.clone();
                std::thread::spawn(move || s.serve(stream));
            }
        });
        server
    }

    fn serve(&self, stream: TcpStream) -> Option<()> {
        let mut from = BufReader::new(stream.try_clone().ok()?);
        let mut line = String::new();
        from.read_line(&mut line).ok()?;
        let mut words = line.split_whitespace();
        let path = words.nth(1)?.to_string();
        let mut headers = HashMap::new();
        loop {
            let mut line = String::new();
            from.read_line(&mut line).ok()?;
            let Some((name, value)) = line.trim().split_once(':') else { break };
            headers.insert(name.to_lowercase(), value.trim().to_string());
        }
        let mut body = vec![0; headers.get("content-length").and_then(|n| n.parse().ok()).unwrap_or(0)];
        from.read_exact(&mut body).ok()?;
        let asked = Asked { path, headers };
        self.asked.lock().unwrap().push(asked.clone());

        let path = asked.path.split('?').next()?;
        let mut more = String::new();
        let (status, kind, body) = match path {
            "/slow" => {
                std::thread::sleep(Duration::from_millis(1500));
                (200, "image/png", String::new())
            }
            "/ad.js" => (200, "text/javascript", "window.ad = 'ad'".into()),
            "/other.js" => (200, "text/javascript", "document.title += ' file'".into()),
            "/file" => {
                more = "Content-Disposition: attachment; filename=\"a b.txt\"\r\n".into();
                (200, "application/octet-stream", "content".into())
            }
            "/to-script" => {
                more = "Location: /script\r\n".into();
                (302, "text/html", String::new())
            }
            "/login" if !asked.headers.contains_key("authorization") => {
                more = "WWW-Authenticate: Basic realm=\"R\"\r\n".into();
                (401, "text/html", "<title>refused</title>".into())
            }
            "/login" => (200, "text/html", "<title>in</title>".into()),
            _ => match page(path, &asked, self.port) {
                Some(text) => (200, "text/html; charset=utf-8", text),
                None => (404, "text/plain", "not here".into()),
            },
        };
        if path == "/csp" {
            more = "Content-Security-Policy: default-src 'none'; sandbox\r\n".into();
        }
        let mut stream = stream;
        write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{more}Connection: close\r\n\r\n{body}", body.len()).ok()
    }

    fn url(&self, host: &str, path: &str) -> String {
        format!("http://{host}.localhost:{}{path}", self.port)
    }

    fn asked(&self, path: &str) -> Vec<Asked> {
        self.asked.lock().unwrap().iter().filter(|a| a.path == path).cloned().collect()
    }
}

// ---- Browser ----

static COUNT: AtomicU32 = AtomicU32::new(0);

struct Browser {
    server: Server,
    directory: PathBuf,
    child: Child,
    number: u32,
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if std::thread::panicking() {
            eprintln!("{}", fs::read_to_string(self.directory.join("log")).unwrap_or_default());
        }
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn program(directory: &Path) -> Command {
    // Another program can be named, for example one that is installed.
    let mut c = Command::new(std::env::var("BROWSER_PROGRAM").unwrap_or(env!("CARGO_BIN_EXE_browser").into()));
    c.arg("--config").arg(directory.join("config/config")).arg("--data").arg(directory.join("data"));
    for proxy in ["http_proxy", "https_proxy", "all_proxy"] {
        c.env_remove(proxy).env_remove(proxy.to_uppercase());
    }
    c.env("XDG_RUNTIME_DIR", directory.join("run")).env("HOME", directory);
    c
}

impl Browser {
    fn start(config: &str) -> Self {
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        // The path of a socket must be short.
        let directory = std::env::temp_dir().join(format!("bt{}-{n}", std::process::id()));
        for d in ["config", "run"] {
            fs::create_dir_all(directory.join(d)).unwrap();
        }
        fs::write(directory.join("config/config"), format!("set lists.update false\nset start-page about:blank\nset download.directory {}\n{config}\n", directory.join("down").display())).unwrap();
        let child = Self::spawn(&directory);
        let b = Self { server: Server::start(), directory, child, number: 0 };
        b.wait_for_start();
        b
    }

    fn spawn(directory: &Path) -> Child {
        let log = fs::File::create(directory.join("log")).unwrap();
        program(directory).stdin(Stdio::null()).stdout(Stdio::null()).stderr(log).spawn().unwrap()
    }

    fn socket(&self) -> Option<PathBuf> {
        fs::read_dir(self.directory.join("run").join(PROGRAM)).ok()?.flatten().map(|e| e.path().join("socket")).find(|p| p.exists())
    }

    fn wait_for_start(&self) {
        self.until("the start", || self.socket().is_some_and(|s| UnixStream::connect(s).is_ok()));
        self.get("{url}");
    }

    #[track_caller]
    fn until(&self, what: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(30), "waiting for {what}");
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    #[track_caller]
    fn run(&self, command: &str) -> Value {
        let mut stream = UnixStream::connect(self.socket().unwrap()).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        writeln!(stream, "{}", json!({"arguments": [format!(":{command}")]})).unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|_| panic!("no answer to {command}"))
    }

    /// Runs a command that has to succeed.
    #[track_caller]
    fn ok(&self, command: &str) {
        let answer = self.run(command);
        assert_eq!(answer["failed"], false, "{command}: {answer}");
    }

    #[track_caller]
    fn get(&self, text: &str) -> String {
        let answer = self.run(&format!("get {text}"));
        answer["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect::<Vec<_>>().join("\n")
    }

    #[track_caller]
    fn wait(&self, text: &str, expected: &str) {
        let start = Instant::now();
        loop {
            let found = self.get(text);
            if found == expected {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "{text} is \"{found}\" and not \"{expected}\"");
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    #[track_caller]
    fn open(&self, host: &str, path: &str, title: &str) {
        self.ok(&format!("open {}", self.server.url(host, path)));
        self.wait("{title}", title);
    }

    /// The value of an expression, seen by our scripts, or by those of the page.
    #[track_caller]
    fn js(&mut self, expression: &str) -> Value {
        self.js_in("", expression)
    }

    #[track_caller]
    fn js_in(&mut self, options: &str, expression: &str) -> Value {
        self.number += 1;
        let mark = format!("#{} ", self.number);
        self.ok(&format!("js --show {options} '{mark}' + JSON.stringify({expression})"));
        let mut found = String::new();
        self.until(expression, || {
            found = self.get("{message}");
            found.starts_with(&mark)
        });
        serde_json::from_str(&found[mark.len()..]).unwrap_or(Value::Null)
    }

    #[track_caller]
    fn js_is(&mut self, expression: &str, expected: Value) {
        let start = Instant::now();
        loop {
            let found = self.js(expression);
            if found == expected {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "{expression} is {found} and not {expected}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Answers a question, after the time in which keys do not count.
    #[track_caller]
    fn answer(&self, keys: &str) {
        std::thread::sleep(Duration::from_millis(600));
        self.ok(&format!("keys {keys}"));
    }

    fn write(&self, name: &str, content: &str) -> String {
        let path = self.directory.join(name);
        fs::write(&path, content).unwrap();
        path.display().to_string()
    }

    /// Ends the program in a way, and starts it again.
    fn again(&mut self, end: impl FnOnce(&mut Self)) {
        end(self);
        let status = self.child.wait().unwrap();
        let socket = self.socket();
        if let Some(s) = socket {
            fs::remove_file(s).unwrap();
        }
        assert!(status.code().is_none_or(|c| c == 0), "{status}");
        self.child = Self::spawn(&self.directory);
        self.wait_for_start();
    }
}

// ---- Tests ----

#[test]
#[ignore = "needs the engine"]
fn pages_and_history() {
    let mut b = Browser::start("");
    b.open("a", "/", "Home");
    b.open("a", "/second", "Second");
    b.ok("back");
    b.wait("{title}", "Home");
    b.ok("forward");
    b.wait("{title}", "Second");
    b.open("a", "/", "Home");
    b.ok("scroll page-down");
    b.js_is("scrollY > 100", json!(true));
    b.ok("scroll bottom");
    b.wait("{scroll}", "end");
    // In steps, and to the same place as at once. What comes in between counts as well.
    b.ok("scroll top ;; set scroll.step 100 ;; set scroll.duration 400");
    b.js_is("scrollY", json!(0));
    b.js("seen = [], addEventListener('scroll', () => seen.push(scrollY))");
    b.ok("scroll down ;; scroll down");
    b.js_is("scrollY", json!(200));
    b.js_is("seen.length > 5 && seen.every((y, i) => !i || y >= seen[i - 1])", json!(true));
    b.ok("set scroll.duration 0");
    b.js("seen = []");
    b.ok("scroll up ;; scroll 50%");
    b.js_is("seen.length > 0 && seen.length < 3 && Math.abs(scrollY / (document.documentElement.scrollHeight - innerHeight) - .5) < .01", json!(true));
    b.ok("find text");
    b.wait("{found}", "1/2");
    b.ok("zoom 150");
    b.js_is("devicePixelRatio", json!(1.5));
    b.ok("open browser:help");
    b.wait("{title}", "Help");
    b.ok("open browser:commands#zoom");
    b.wait("{url}", "browser:commands#zoom");
    b.js_is("scrollY > 300", json!(true));
    b.ok("help search.w");
    b.wait("{title}", "Settings");
    b.js_is("scrollY > 300 && Math.abs(document.getElementById('search.<name>').getBoundingClientRect().top) < 5", json!(true));
    b.ok("tab-close ;; open browser:manual/config");
    b.wait("{title}", &format!("{PROGRAM}(5)"));
    let source = format!("view-source:{}", b.server.url("a", "/second"));
    b.ok(&format!("open {source}"));
    b.wait("{url}", &source);
    // Nothing that tells this program from others.
    let url = b.server.url("a", "/who");
    b.ok(&format!("open {url}"));
    b.wait("{url}", &url);
    b.until("the title", || b.get("{title}").contains("Chrome/"));
    assert!(!b.get("{title}").contains("QtWebEngine"), "{}", b.get("{title}"));
    let who = b.server.asked("/who")[0].clone();
    assert!(who.headers["accept-language"].starts_with("en-US") && !who.headers.values().any(|v| v.to_lowercase().contains("qt")), "{who:?}");
    assert!(!who.headers.values().any(|v| v.to_lowercase().contains(PROGRAM)), "{who:?}");
    // The same from a shell.
    let output = program(&b.directory).arg(":get {host}").output().unwrap();
    assert_eq!((output.status.code(), String::from_utf8_lossy(&output.stdout).trim()), (Some(0), "a.localhost"));
    assert_eq!(program(&b.directory).arg(":nonsense").output().unwrap().status.code(), Some(1));
    // Everything that is no address is searched for.
    let search = b.server.url("a", "/second?q={}");
    b.ok(&format!("set search.default {search}"));
    b.ok("open 3.14 is no address");
    b.wait("{url}", &search.replace("{}", "3.14+is+no+address"));
    b.ok("set open.address \\S+\\.(com|org)(/\\S*)?");
    b.ok("open notes.net");
    b.wait("{url}", &search.replace("{}", "notes.net"));
    b.ok("quit");
    assert_eq!(b.child.wait().unwrap().code(), Some(0));
}

#[test]
#[ignore = "needs the engine"]
fn pages_cannot_reach_the_browser() {
    let mut b = Browser::start("");
    b.open("a", "/second", "Second");
    for i in [0, 1] {
        b.js_in("--page", &format!("document.links[{i}].click()"));
    }
    b.js_in("--page", "location.assign('browser:help')");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(b.get("{title} {total}"), "Second 1");
    // Not even by name.
    assert_eq!(b.js_in("--page", "Object.getOwnPropertyNames(window).filter(n => n === 'br' || /^x[0-9a-f]{32}$/.test(n))"), json!([]));
    assert_eq!(b.js("typeof br.hints"), json!("function"));
    b.js_in("--page", "void fetch('browser:start').then(() => document.title = 'read', () => document.title = 'refused')");
    b.wait("{title}", "refused");
}

/// Two sites must not find out that it is the same browser that visits them.
#[test]
#[ignore = "needs the engine"]
fn pages_cannot_recognise_the_browser() {
    let mut seen = Vec::new();
    let mut names = Vec::new();
    for _ in 0..2 {
        let mut b = Browser::start("");
        b.write("config/filters", "/ad.js$script,xhr,redirect=noopjs\n");
        for site in ["a", "b"] {
            b.ok(&format!("open {}", b.server.url(site, "/trick")));
            b.until("the frame", || b.get("{title}").starts_with("seen"));
            seen.push(b.get("{title}"));
            b.until("the filter", || {
                b.ok(&format!("open {}", b.server.url(site, "/fetch")));
                std::thread::sleep(Duration::from_millis(500));
                b.get("{title}").contains("resource")
            });
            let found: Value = serde_json::from_str(&b.get("{title}")).unwrap();
            assert_eq!(found[1], json!(["no", "no", "no", "no"]));
            assert_eq!(found[2], json!([]), "requests of our scripts");
            // It worked there, and works nowhere else.
            let name = found[0].as_str().unwrap().to_string();
            b.js_in("--page", &format!("fetch('{name}').then(() => document.title = 'yes', () => document.title = 'no')"));
            b.wait("{title}", "no");
            names.push(name);
        }
    }
    assert!(seen[0].contains("addEventListener plan"), "{seen:?}");
    assert!(seen.iter().all(|s| *s == seen[0]), "{seen:?}");
    names.dedup();
    assert!(names.len() == 4 && names.iter().all(|n| n.starts_with("browser-resource:")), "{names:?}");
}

#[test]
#[ignore = "needs the engine"]
fn nothing_remains_on_disk() {
    let mut b = Browser::start("");
    b.ok(&format!("open {}", b.server.url("a", "/store")));
    b.until("the page", || b.get("{title}").starts_with("cookie="));
    b.open("b", "/", "Home");
    b.js_in("--page", "document.links[0].click()");
    b.wait("{title}", "Second");
    std::thread::sleep(Duration::from_millis(500));
    let sites = b.directory.join("data/sites");
    assert_eq!(fs::read_dir(sites.join("Visited Links")).unwrap().count(), 0);
    b.ok("clear-data history");
    assert_eq!(b.get("{title}"), "Second");
    b.ok("quit");
    b.child.wait().unwrap();
    let left: Vec<String> = fs::read_dir(&sites).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    assert!(left.iter().all(|n| n.starts_with("Cookies")), "{left:?}");
    for file in left {
        let text = fs::read(sites.join(&file)).unwrap();
        assert!(!text.windows(9).any(|w| w == b"localhost"), "{file}");
    }
}

#[test]
#[ignore = "needs the engine"]
fn scripts_and_filters() {
    let mut b = Browser::start("");
    b.open("a", "/script", "script");
    b.ok("site javascript off");
    b.wait("{title} {javascript}", "no script -js");
    // Also after a redirect, and only for this site.
    b.open("b", "/script", "script");
    b.open("a", "/to-script", "no script");
    b.open("b", "/to-script", "script");
    assert!(b.run("site nonsense on")["failed"] == true);
    // Scripts of the user do not need those of the page.
    b.open("a", "/script", "no script");
    b.js_is("1 + 1", json!(2));

    b.open("a", "/second", "Second");
    b.ok("site javascript on");
    b.open("a", "/content", "Content ad");
    b.write("config/filters", "||a.localhost^*/ad.$image,script\na.localhost##.ad\na.localhost##+js(set, tested, true)\nb.localhost##.ad\nb.localhost##+js(set, tested, true)\n");
    b.ok("forget-changes");
    b.until("the filters", || {
        b.ok("reload");
        std::thread::sleep(Duration::from_millis(300));
        b.get("{title}") == "Content none"
    });
    b.wait("{blocked}", "2 blocked");
    b.js_is("[...document.querySelectorAll('div')].map(d => getComputedStyle(d).display)", json!(["none", "block"]));
    assert_eq!(b.js_in("--page", "window.tested"), json!(true));
    // In a frame that has a process of its own, too.
    b.until("the frame", || !b.server.asked("/framed").is_empty());
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(b.js_in("--page", "window.told"), json!("true,none"));
    b.ok("open browser:site");
    b.wait("{title}", "Site");
    assert!(b.js("document.body.innerText").as_str().unwrap().contains("/ad.js"));
    b.ok("back");
    b.wait("{title}", "Content none");
    b.ok("trust");
    b.wait("{title} {trusted}", "Content ad unfiltered");
    b.ok("rule a.localhost * image block");

    // The names of all classes of a page are one message, which was too long for the engine.
    b.write("config/filters", "##.number-of-a-class-59999\n");
    std::thread::sleep(Duration::from_millis(700));
    b.open("b", "/classes", "Classes");
    b.wait("{progress}", "");
    b.js_is("getComputedStyle(document.querySelector('#last')).display", json!("block"));
    b.js_is("getComputedStyle(document.querySelector('.number-of-a-class-59999')).display", json!("none"));
}

#[test]
#[ignore = "needs the engine"]
fn scripts_of_other_sites() {
    let b = Browser::start("");
    let all = "own file frame";
    b.open("a", "/others", all);
    let only_own = || {
        let before = b.server.asked("/other").len();
        b.wait("{title} {javascript}", "own -3p-js");
        b.until("the frame", || b.server.asked("/other").len() > before);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(b.get("{title}"), "own");
    };
    b.ok("site javascript first-party");
    only_own();
    // One host as an exception.
    b.ok("rule a.localhost b.localhost * noop ;; reload");
    b.wait("{title} {javascript}", &format!("{all} -3p-js"));
    b.ok("rule a.localhost b.localhost * remove ;; reload");
    only_own();
    // What is set for the site counts more than what is set for all, before and after.
    b.ok("site --everywhere javascript off");
    b.wait("{javascript} {message}", "-3p-js javascript: * off (until the browser ends). But a.localhost has a value of its own, first-party");
    b.open("b", "/script", "no script");
    b.ok("site javascript on");
    b.wait("{title} {javascript}", "script ");
    // All three with one key.
    b.open("a", "/others", "own");
    for (state, title) in [("", all), ("-js", "own"), ("-3p-js", "own"), ("", all)] {
        b.ok("keys sj");
        b.wait("{title} {javascript}", &format!("{title} {state}"));
    }
}

#[test]
#[ignore = "needs the engine"]
fn hints_and_typing() {
    let mut b = Browser::start("set hint.letters asdf");
    b.open("a", "/picture", "Picture");
    b.ok("hint links message {link}");
    b.wait("{mode}", "hint");
    std::thread::sleep(Duration::from_millis(300));
    b.ok("keys a");
    b.wait("{message}", &b.server.url("a", "/--script=/tmp/x.lua"));
    b.open("a", "/links", "Links");
    let label = |b: &Browser| b.until("labels", || b.get("{mode}") == "hint");
    // A real click.
    b.ok("hint");
    label(&b);
    std::thread::sleep(Duration::from_millis(400));
    b.ok("keys s");
    b.wait("{title}", "trusted true");
    b.ok("hint inputs");
    std::thread::sleep(Duration::from_millis(400));
    b.ok("keys a");
    b.wait("{mode}", "insert");
    b.ok("keys some<Space>text");
    b.js_is("document.querySelector('input').value", json!("some text"));
    b.ok("keys <Escape>");
    b.wait("{mode}", "");
    // What is in a frame of another site is found, too.
    b.ok("hint inputs");
    std::thread::sleep(Duration::from_millis(400));
    b.ok("keys s");
    b.wait("{mode}", "insert");
    b.ok("keys abc");
    b.wait("{title}", "inside abc");
    b.ok("keys <Escape>");
    b.ok("hint links background");
    std::thread::sleep(Duration::from_millis(400));
    b.ok("keys s");
    b.wait("{total}", "2");
    b.ok("tab-next");
    b.wait("{title} {host}", "Second b.localhost");
    b.ok("tab-close");
    b.ok("hint links");
    std::thread::sleep(Duration::from_millis(400));
    b.ok("keys s");
    b.wait("{title} {host}", "Second b.localhost");
    b.open("a", "/links", "Links");
    b.ok("hint links yank");
    std::thread::sleep(Duration::from_millis(400));
    b.ok("keys a");
    b.wait("{clipboard}", &b.server.url("a", "/second"));
    // Where the page allows no scripts.
    b.ok(&format!("open {}", b.server.url("a", "/csp")));
    b.wait("{title}", "Strict");
    b.ok("hint");
    std::thread::sleep(Duration::from_millis(400));
    b.ok("keys a");
    b.wait("{title}", "Second");

    b.open("a", "/", "Home");
    b.js("getSelection().selectAllChildren(document.querySelector('a'))");
    b.ok("yank selection");
    b.wait("{clipboard}", "second");

    let script = b.write("editor", "printf ' and after' >> \"$1\"\necho >> \"$1\"\n");
    b.ok(&format!("set editor sh {script} {{file}}"));
    b.open("a", "/edit", "Edit");
    b.ok("focus-input");
    b.wait("{mode}", "insert");
    b.ok("edit-text");
    b.js_is("document.querySelector('textarea').value", json!("before and after"));
}

#[test]
#[ignore = "needs the engine"]
fn line_editing() {
    let b = Browser::start("bind o prompt --fixed=message {url}");
    let typed = |keys: &str| {
        b.ok("message -");
        b.ok(&format!("keys :message<Space>{keys}<Return>"));
        b.wait("{mode}", "");
        b.get("{message}")
    };
    for (keys, text) in [
        ("one.two<Backspace>", "one.tw"),
        ("one<Space>two.three<Ctrl-w>x", "one x"),
        ("one<Space>two.three<Ctrl-Backspace>x", "one two.x"),
        ("one<Space>two<Ctrl-Left>X", "one Xtwo"),
        ("one<Space>two<Alt-b><Alt-b><Alt-f>X", "oneX two"),
        ("one<Left><Delete>", "on"),
        ("one<Space>two<Alt-b><Ctrl-k>x", "one x"),
        ("one<Space>two<Alt-b><Ctrl-u>message<Space>", "two"),
        ("one<Space>two<Alt-b><Alt-d>x<Ctrl-y>", "one xtwo"),
        ("ab<Ctrl-t>", "ba"),
        ("one<Space>two<Ctrl-w><Ctrl-z>", "one two"),
        ("one<Space>two<Ctrl-w><Ctrl-z><Ctrl-Shift-z>x", "one x"),
        ("one<Space>two<Ctrl-Shift-Left>x", "one x"),
        ("one<Space>two<Ctrl-Shift-Left><Left>x", "one xtwo"),
        ("one<Shift-Left><Shift-Left><Shift-Right>x", "onx"),
        ("one<Space>two<Ctrl-Shift-Left><Ctrl-c><End><Ctrl-v>", "one twotwo"),
        ("one<Space>two<Ctrl-Shift-Left><Ctrl-x><Ctrl-v><Ctrl-v>", "one twotwo"),
        ("é<Space>𝒳y<Ctrl-Left>x", "é x𝒳y"),
        ("𝒳<Backspace>x", "x"),
    ] {
        assert_eq!(typed(keys), text, "{keys}");
    }
    assert_eq!(b.get("{clipboard}"), "two");
    // All of it is there, or nothing.
    b.ok("keys :<Ctrl-a><Backspace>");
    b.wait("{mode}", "");
    b.ok("keys o<Ctrl-a>x<Return>");
    b.wait("{message}", "xabout:blank");
    b.ok("keys o<Ctrl-u><Backspace>");
    b.wait("{mode}", "");
    for set in ["prompt.cursor block", "prompt.cursor underline", "prompt.cursor-blink 30", "prompt.cursor-width 9"] {
        b.ok(&format!("set {set}"));
        b.ok(&format!("keys o{}<Ctrl-a>", "x".repeat(300)));
        std::thread::sleep(Duration::from_millis(100));
        b.ok("keys <Escape>");
    }
    // Nothing of a password can be had afterwards.
    b.ok(&format!("open {}", b.server.url("a", "/login")));
    b.wait("{mode}", "prompt");
    b.answer("me<Return>");
    b.answer("pass<Space>word<Ctrl-w>");
    for action in ["paste-deleted", "copy", "delete-left"] {
        let answer = b.run(&format!("line {action}"));
        assert_eq!((&answer["failed"], &answer["lines"]), (&json!(true), &json!([])), "{action}");
    }
    b.ok("keys pass<Return>");
    b.wait("{title}", "in");
    b.ok("prompt");
    assert_eq!(b.run("line undo")["failed"], true);
    b.ok("keys x<Ctrl-z><Backspace>");
    b.wait("{mode}", "");
}

#[test]
#[ignore = "needs the engine"]
fn password_manager() {
    let mut b = Browser::start("");
    let entry = b.directory.join("entry").display().to_string();
    b.ok(&format!("set form.store sh -c 'cat > \"$0\"' {entry}"));
    b.ok(&format!("set form.query sh -c 'grep -q ^http && cat \"$0\"' {entry}"));
    b.open("a", "/form", "Form");
    b.js("(() => { const f = document.forms[0]; f.user.value = 'me'; f.pw.value = 'p\"ä'; f.stay.checked = true; f.lang.value = 'en'; f.more.value = 'two\\nlines' })()");
    b.ok("store");
    b.until("the entry", || fs::read_to_string(&entry).is_ok_and(|t| t.ends_with('\n')));
    let stored: Value = serde_json::from_str(&fs::read_to_string(&entry).unwrap()).unwrap();
    let mut fields: Vec<(&str, &str)> = stored.as_object().unwrap().iter().filter(|(k, _)| k.starts_with("field.")).map(|(k, v)| (k.as_str(), v.as_str().unwrap())).collect();
    fields.sort();
    assert_eq!(fields, [("field.lang:select", "en"), ("field.more:textarea", "two\nlines"), ("field.pw:password", "p\"ä"), ("field.stay:checkbox", "yes"), ("field.user", "me")]);
    assert_eq!(stored["url"], b.server.url("a", ""));

    b.ok("reload");
    b.js_is("document.forms[0]?.pw.value", json!(""));
    b.ok("fill");
    b.wait("{message}", "filled 5 fields");
    assert_eq!(b.get("{title}"), "typed p\"ä");
    b.js_is("(f => [f.user.value, f.stay.checked, f.lang.value, f.more.value, f.token.value])(document.forms[0])", json!(["me", true, "en", "two\nlines", "s3cret"]));
    // Also without the word in front, if there is no name.
    b.ok("reload");
    b.js_is("document.forms[0]?.pw.value", json!(""));
    b.js("document.forms[0].pw.removeAttribute('name')");
    let nameless = json!({"eid": "form.1", "type": "form", "url": b.server.url("a", ""), ":password": "short"}).to_string();
    let old = fs::read_to_string(&entry).unwrap();
    fs::write(&entry, nameless).unwrap();
    b.ok("fill");
    b.wait("{message}", "filled 1 field");
    b.js_is("document.querySelector('[type=password]').value", json!("short"));
    fs::write(&entry, old).unwrap();
    // For another site only after a question.
    b.open("b", "/form", "Form");
    b.ok("fill");
    b.until("the question", || b.get("{mode}") == "prompt" || b.run("get x").is_object());
    std::thread::sleep(Duration::from_millis(500));
    b.js_is("document.forms[0].pw.value", json!(""));
    b.answer("y");
    b.wait("{message}", "filled 5 fields");
    b.js_is("document.forms[0].pw.value", json!("p\"ä"));
}

#[test]
#[ignore = "needs the engine"]
fn names_of_fields() {
    let mut b = Browser::start("");
    let entry = b.directory.join("entry").display().to_string();
    b.ok(&format!("set form.store sh -c 'cat > \"$0\"' {entry}"));
    b.ok(&format!("set form.query cat {entry}"));
    b.ok("set form.typing false");
    let values = ["me", "m@a.example", "p", "one", "two", "1", "2", "secret", "99", "de", "long\ntext", "true", "l", "w", "odd"].map(str::to_string);
    let all = "[...document.forms[0].elements]";
    let state = format!("{all}.filter(e => e.type !== 'radio').map(e => e.type === 'checkbox' ? String(e.checked) : e.value).toSpliced(12, 0, document.forms[0].elements.size.value)");
    let empty = ["", "", "", "", "", "", "", "", "", "", "", "false", "", "", ""];
    // Stores the whole form.
    let store_is = |b: &mut Browser, expected: &[&str]| {
        let _ = fs::remove_file(&entry);
        b.js(&format!("(() => {{ const v = {}; let i = 0; for (const e of {all}) if (e.type === 'radio') e.checked = e.value === v[12], i = 13; else if (e.type === 'checkbox') e.checked = true, i++; else e.value = v[i++]; }})()", json!(values)));
        b.js_is(&state, json!(values));
        b.ok("store");
        b.until("the entry", || fs::read_to_string(&entry).is_ok_and(|t| t.ends_with('\n')));
        let stored: Value = serde_json::from_str(&fs::read_to_string(&entry).unwrap()).unwrap();
        let mut found: Vec<String> = stored.as_object().unwrap().iter().filter(|(k, _)| !["eid", "type", "url"].contains(&k.as_str())).map(|(k, v)| format!("{k}={}", v.as_str().unwrap())).collect();
        let mut expected = expected.to_vec();
        found.sort();
        expected.sort();
        assert_eq!(found, expected);
    };
    let fill = |b: &mut Browser, n: usize| {
        b.ok("reload");
        b.js_is(&state, json!(empty));
        b.ok("fill");
        b.wait("{message}", &format!("filled {n} fields"));
    };
    b.open("a", "/fields", "Fields");
    store_is(&mut b, &[
        "field.user:text=me", "field.#mail:email=m@a.example", "field.#plain=p", "field.twice:text=one", "field.twice:text#2=two", "field.:tel=1", "field.:tel#2=2",
        "field.pw:password=secret", "field.#pin:password=99", "field.#lang:select=de", "field.more:textarea=long\ntext", "field.#stay:checkbox=yes", "field.size:radio=l", "field.url=w", "field.a#2:b=odd",
    ]);
    fill(&mut b, 15);
    b.js_is(&state, json!(values));

    // Another format, while the entry still has the old one.
    b.ok("set form.fields {autocomplete} #{id} {name} {type}");
    fill(&mut b, 15);
    b.js_is(&state, json!(values));
    store_is(&mut b, &["username=me", "#mail=m@a.example", "#plain=p", "#b1=one", "#b2=two", "tel=1", "tel#2=2", "current-password=secret", "#pin=99", "#lang=de", "more=long\ntext", "#stay=yes", "size=l", "#web:site=w", "#$&=odd"]);
    fill(&mut b, 15);
    b.js_is(&state, json!(values));
    // No field is called like something else in an entry.
    b.ok("set form.fields {name} '{type} no {id}'");
    store_is(&mut b, &["user=me", "email no mail=m@a.example", "twice=one", "twice#2=two", "pw=secret", "password no pin=99", "select no lang=de", "more=long\ntext", "checkbox no stay=yes", "size=l", "a#2:b=odd"]);
    fill(&mut b, 11);

    // Names of entries from before, or written by hand.
    b.ok("reset form.fields");
    let site = b.server.url("a", "");
    let mut by_hand = |fields: Value, expected: &[(usize, &str)]| {
        let mut entry_ = fields.as_object().unwrap().clone();
        let n = entry_.len();
        entry_.insert("url".into(), json!(site));
        fs::write(&entry, Value::Object(entry_).to_string()).unwrap();
        fill(&mut b, n);
        let mut wanted = empty;
        expected.iter().for_each(|(i, v)| wanted[*i] = v);
        b.js_is(&state, json!(wanted));
    };
    by_hand(json!({"field.:email": "x", "field.:password": "y", "field.:tel#2": "z"}), &[(1, "x"), (8, "y"), (6, "z")]);
    by_hand(json!({"field.mail:email": "x", "field.c1:password": "y", "field.plain": "z"}), &[(1, "x"), (7, "y"), (2, "z")]);
    by_hand(json!({":password": "x", "field.user": "y", "field.plain:text": "z"}), &[(8, "x"), (0, "y"), (2, "z")]);

    // An `id` that is another one each time.
    b.js("document.forms[0].innerHTML = '<input id=n8 type=text><input id=n9 type=password>'");
    b.js_is(&format!("{all}.length"), json!(2));
    fs::write(&entry, json!({"url": site, "field.#n1:text": "me", "field.#n2:password": "secret"}).to_string()).unwrap();
    b.ok("fill");
    b.wait("{message}", "filled 2 fields");
    b.js_is(&format!("{all}.map(e => e.value)"), json!(["me", "secret"]));
}

/// Pages that want to see somebody typing.
#[test]
#[ignore = "needs the engine"]
fn strange_forms() {
    let mut b = Browser::start("");
    let entry = b.directory.join("entry").display().to_string();
    b.ok(&format!("set form.query cat {entry}"));
    b.ok(&format!("set form.store sh -c 'cat > \"$0\"' {entry}"));
    // Codes of some of these letters are also those of keys that move the cursor.
    let secret = "aB.%&'(9-ü";
    let sites = [b.server.url("a", ""), b.server.url("b", "")];
    let record = |site: &str| {
        let names = [("user", "me"), ("late", "l"), ("locked", "k"), ("own", "o.n"), ("phone", "1234567"), ("upper", "abc"), ("short", "12345"), ("refused", "r")];
        let mut record: serde_json::Map<String, Value> = names.iter().map(|(n, v)| (format!("field.{n}"), json!(v))).collect();
        record.extend([("url".into(), json!(site)), ("field.:password".into(), json!(secret))]);
        fs::write(&entry, Value::Object(record).to_string()).unwrap();
    };
    let done = json!(["me", "l", "k", "o.n", "123 456 7", "ABC", "123", "r", secret, false]);
    record(&sites[0]);
    b.open("a", "/strange", "Strange");
    for _ in 0..2 {
        b.ok("message filling");
        b.ok("fill");
        b.wait("{message}", "filled 9 fields");
        assert_eq!(b.js_in("--page", "state()"), done);
    }
    // Every field was left, also the last one, where the cursor still is.
    assert_eq!(b.js_in("--page", "model.left.slice(-9)"), json!(["user", "late", "locked", "own", "phone", "upper", "short", "refused", "pw"]));
    assert_eq!(b.js("document.activeElement.type"), json!("password"));
    // What is stored is what was typed, and only once.
    b.ok("store");
    b.until("the entry", || fs::read_to_string(&entry).is_ok_and(|t| t.ends_with('\n')));
    let stored: Value = serde_json::from_str(&fs::read_to_string(&entry).unwrap()).unwrap();
    assert_eq!((&stored["field.#pw:password"], stored.as_object().unwrap().keys().filter(|k| k.starts_with("field.")).count()), (&json!(secret), 9));
    // Without what was typed, stars are not worth storing.
    b.js("(pw => { pw.nextSibling.remove(); pw.value = '***' })(document.querySelector('#pw'))");
    b.ok("store");
    b.wait("{message}", "The page shows only stars instead of the password, so the form cannot be stored.");
    assert!(fs::read_to_string(&entry).unwrap().contains("aB."));

    // In a frame of another site, and then without typing.
    record(&sites[1]);
    b.open("a", "/strange-frame", "Around");
    b.until("the frame", || b.get("{title}").starts_with('['));
    b.ok("message filling");
    b.ok("fill");
    b.wait("{title}", &done.to_string());
    record(&sites[0]);
    b.ok("set form.typing false");
    b.open("a", "/strange", "Strange");
    b.ok("message filling");
    b.ok("fill");
    b.wait("{message}", "filled 9 fields");
    assert_eq!(b.js_in("--page", "state()")[8], json!("ü"));
}

/// The engine takes half a minute to write cookies. So this is not in the test below.
#[test]
#[ignore = "needs the engine"]
fn dark_pages() {
    let mut b = Browser::start("set color-scheme dark\nset engine.flags --blink-settings=hideScrollbars=true\nset dark.background #010203\nset dark.foreground #a0b0c0");
    let (back, front) = ("rgb(1, 2, 3)", "rgb(160, 176, 192)");
    let colours = "['body backgroundColor', '#p color', '#p backgroundColor', 'i backgroundColor'].map(x => { const [e, p] = x.split(' '); return getComputedStyle(document.querySelector(e))[p] })\
        .concat(getComputedStyle(own.shadowRoot.querySelector('b')).color)";
    let (red, clear) = ("rgb(255, 0, 0)", "rgba(0, 0, 0, 0)");
    let (bright, dark) = (json!(["rgb(255, 255, 255)", "rgb(0, 0, 0)", "rgb(238, 238, 238)", red, "rgb(0, 0, 0)"]), json!([back, front, clear, red, front]));
    b.open("a", "/bright", "Bright");
    b.js_is("matchMedia('(prefers-color-scheme: dark)').matches", json!(true));
    b.js_is(colours, bright.clone());
    // At once, without loading the page again.
    b.js("window.same = 1");
    b.ok("site dark toggle");
    b.js_is(colours, dark.clone());
    b.ok("set dark.background #040506");
    b.js_is("getComputedStyle(document.body).backgroundColor", json!("rgb(4, 5, 6)"));
    b.ok("set dark.background #010203");
    // The page cannot see how it is set up.
    b.js_is("document.adoptedStyleSheets.some(s => [...s.cssRules].some(r => r.cssText.includes('--dark')))", json!(false));
    b.write("config/dark.css", "#p { color: rgb(9, 9, 9) !important } @site b.localhost { #p { color: rgb(8, 8, 8) !important } }");
    b.js_is("getComputedStyle(p).color", json!("rgb(9, 9, 9)"));
    fs::remove_file(b.directory.join("config/dark.css")).unwrap();
    b.js_is(colours, dark.clone());
    b.ok("set dark.keep [role=switch], #p");
    b.js_is("[getComputedStyle(p).color, getComputedStyle(document.body).color]", json!(["rgb(0, 0, 0)", front]));
    b.ok("set dark.keep \"\"");
    b.ok("site dark toggle");
    b.js_is(colours, bright);
    b.js_is("window.same", json!(1));

    // Behind the page, for the time until the next one is there: its colour, or white if it has none.
    let behind = |b: &mut Browser, expected: &str| {
        let start = Instant::now();
        while b.js("br.background()") != json!(expected) {
            assert!(start.elapsed() < Duration::from_secs(20), "not {expected}: {}", b.js("br.background()"));
        }
    };
    behind(&mut b, "#ffffff");
    b.js("document.body.style.background = 'rgb(25, 51, 77)'");
    behind(&mut b, "#19334d");
    b.js("document.body.style.background = 'rgb(0 0 0 / .5)'");
    behind(&mut b, "#ffffff");
    b.js("document.documentElement.style.colorScheme = 'light dark'");
    behind(&mut b, "#121212");
    b.js("document.body.style.background = '#fed', document.documentElement.style.background = 'linear-gradient(red, blue)'");
    b.js("document.documentElement.style.colorScheme = ''");
    behind(&mut b, "#ffffff");

    b.ok("site dark default");
    b.ok("site --everywhere dark css");
    b.open("a", "/bright", "Bright");
    b.js_is(colours, dark);
    behind(&mut b, "#010203");
    // One that is dark already stays as it is, unless it only seems to be.
    b.open("a", "/night", "Night");
    b.js_is("[document.body, document.querySelector('p')].map(e => getComputedStyle(e)).map(s => s.backgroundColor + s.color)", json!(["rgb(17, 17, 34)rgb(0, 0, 0)", "rgba(0, 0, 0, 0)rgb(238, 238, 238)"]));
    b.ok("set dark.only-bright false");
    b.js_is("getComputedStyle(document.body).backgroundColor", json!(back));
    b.ok("set dark.only-bright true");
    b.open("a", "/late", "Late");
    b.js_is("getComputedStyle(document.body).backgroundColor", json!("rgb(17, 17, 34)"));
    b.js_is("document.querySelector('main') && getComputedStyle(document.querySelector('main')).backgroundColor", json!(clear));
    // Only what is behind something, and no icons.
    b.open("a", "/backgrounds", "Backgrounds");
    let marks = "(n => [...document.querySelectorAll('body [id], [contenteditable] *')].map(e => [e.id, n && e.getAttribute(n)]).filter(x => x[1]).map(x => x.join(' ')))\
        (wide.getAttributeNames().find(n => /^x\\d+$/.test(n)))";
    let expected = json!(["wide picture", "cover picture", "light light", "both picture", "mask mask", "before lightbefore"]);
    b.js_is(marks, expected.clone());
    b.js_is("[getComputedStyle(light).backgroundImage, getComputedStyle(before, '::before').backgroundImage, getComputedStyle(mask).backgroundColor]", json!(["none", "none", front]));
    b.js_is("getComputedStyle(wide).boxShadow.match(/([0-9.]+)\\)/)[1]", json!("0.9"));
    b.ok("set dark.backgrounds 30");
    b.js_is("getComputedStyle(wide).boxShadow.match(/([0-9.]+)\\)/)[1]", json!("0.7"));
    // Also for what comes later, and under another name in each document.
    b.js("photo.textContent = 'x', photo.className = 'y', name = wide.getAttributeNames().find(n => /^x\\d+$/.test(n))");
    b.js_is("photo.getAttribute(name)", json!("picture"));
    b.ok("reload");
    b.js_is(marks, expected);
    b.js_is("!!name && !wide.hasAttribute(name)", json!(true));
    b.ok("set dark.style invert");
    b.js_is("getComputedStyle(document.documentElement).filter", json!("invert(1) hue-rotate(180deg)"));

    b.write("config/dark.css.new", "p { top: 0 }");
    b.ok("set editor sh -c 'cp \"$0\" \"$0.old\"; cat \"$0.new\" > \"$0\"' {file}");
    b.ok("edit dark");
    b.until("the style", || fs::read_to_string(b.directory.join("config/dark.css")).is_ok_and(|t| t.contains("top")));
    assert!(fs::read_to_string(b.directory.join("config/dark.css.old")).unwrap().contains("@site"));
}

#[test]
#[ignore = "needs the engine"]
fn cookies_after_a_crash() {
    let mut b = Browser::start("");
    b.ok("open -t about:blank");
    b.open("a", "/store", "cookie= local=undefined indexed=undefined");
    let file = b.directory.join("data/sites/Cookies");
    let start = Instant::now();
    while !fs::read(&file).is_ok_and(|t| String::from_utf8_lossy(&t).contains("a.localhost")) {
        assert!(start.elapsed() < Duration::from_secs(50), "the cookie is not written");
        std::thread::sleep(Duration::from_millis(500));
    }
    b.again(|b| b.child.kill().unwrap());
    b.open("a", "/store", "cookie= local=undefined indexed=undefined");
}

/// Of these, the engine does not tell that they are there.
#[test]
#[ignore = "needs the engine"]
fn cookies_of_earlier_sessions() {
    let mut b = Browser::start("");
    let set = |b: &Browser, host: &str| {
        b.ok(&format!("open {}", b.server.url(host, "/set")));
        b.wait("{title}{progress}", "Set");
    };
    for host in ["a", "b", "c"] {
        set(&b, host);
        b.ok("site --keep cookies allow");
    }
    let end = |b: &mut Browser| assert!(Command::new("kill").arg(b.child.id().to_string()).status().unwrap().success());
    b.again(end);
    for host in ["a", "b", "c"] {
        b.open(host, "/cookies", "cookies x=1; y=2");
    }
    // The rules were changed while the browser was not running.
    let rules = b.directory.join("config/rules");
    b.again(|b| {
        end(b);
        b.child.wait().unwrap();
        let text = fs::read_to_string(&rules).unwrap();
        assert!(text.contains("cookies: b.localhost allow\n"), "{text}");
        fs::write(&rules, text.replace("cookies: b.localhost allow\n", "")).unwrap();
    });
    b.open("b", "/cookies", "cookies none");
    b.open("a", "/cookies", "cookies x=1; y=2");
    b.again(end);
    b.open("a", "/cookies", "cookies x=1; y=2");
    b.ok("clear-data site");
    b.open("a", "/cookies", "cookies none");
    b.open("c", "/cookies", "cookies x=1; y=2");
    b.again(end);
    b.ok("clear-data all");
    b.open("c", "/cookies", "cookies none");
}

#[test]
#[ignore = "needs the engine"]
fn stored_data() {
    let mut b = Browser::start("");
    const NEW: &str = "cookie= local=undefined indexed=undefined";
    const OLD: &str = "cookie=c=1 local=1 indexed=1";
    b.ok("open -t about:blank");
    b.ok("open -t about:blank");
    b.open("a", "/store", NEW);
    b.ok("reload");
    b.wait("{title}", OLD);
    // Private windows have their own.
    b.ok(&format!("open -p {}", b.server.url("a", "/store")));
    b.wait("{title} {private}", &format!("{NEW} private"));
    b.ok("window-close");
    b.ok("tab-close");
    b.until("the deletion", || !fs::read_to_string(b.directory.join("data/stored")).unwrap_or_default().contains("a.localhost"));
    b.ok("open -t about:blank");
    b.open("a", "/store", NEW);
    // The same after the program was killed, but not for sites that may keep theirs.
    b.ok("site --keep cookies allow");
    b.ok("site --keep storage allow");
    b.ok("open -t about:blank");
    b.open("b", "/store", NEW);
    b.ok("reload");
    b.wait("{title}", OLD);
    std::thread::sleep(Duration::from_millis(1500));
    b.again(|b| b.child.kill().unwrap());
    b.open("b", "/store", NEW);
    // The engine takes a while to write some of it.
    b.open("a", "/store", "cookie= local=undefined indexed=1");
    b.ok("reload");
    b.wait("{title}", OLD);
    // At the end, everything else is deleted.
    b.again(|b| assert!(Command::new("kill").arg(b.child.id().to_string()).status().unwrap().success()));
    assert!(!fs::read_to_string(b.directory.join("data/stored")).unwrap_or_default().contains("b.localhost"));
    b.open("a", "/store", OLD);
    b.ok("clear-data site");
    std::thread::sleep(Duration::from_millis(1500));
    b.ok("reload");
    b.wait("{title}", NEW);
    // Pages of others get nothing to store.
    b.open("a", "/third", "Third");
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(fs::read_to_string(b.directory.join("data/stored")).unwrap_or_default().matches("b.localhost").count(), 0);
    b.ok("site cookies block");
    b.ok(&format!("open {}", b.server.url("a", "/store")));
    std::thread::sleep(Duration::from_millis(800));
    assert!(!b.get("{title}").contains("=1"), "{}", b.get("{title}"));
}

#[test]
#[ignore = "needs the engine"]
fn questions_and_downloads() {
    let b = Browser::start("");
    b.open("a", "/ask", "Ask");
    b.wait("{mode}", "prompt");
    b.answer("<Ctrl-u>me<Return>");
    b.answer("y");
    b.wait("{title}", "metrue");
    b.open("a", "/where", "Where");
    b.answer("N");
    b.wait("{title}", "error 1");
    b.until("the rule", || fs::read_to_string(b.directory.join("config/rules")).is_ok_and(|t| t.contains("location: a.localhost block")));
    b.ok(&format!("open {}", b.server.url("a", "/login")));
    b.wait("{mode}", "prompt");
    b.answer("me<Return>");
    b.answer("pass<Return>");
    b.wait("{title}", "in");
    assert_eq!(b.server.asked("/login").last().unwrap().headers["authorization"], "Basic bWU6cGFzcw==");

    b.ok(&format!("open {}", b.server.url("a", "/file")));
    b.wait("{mode}", "prompt");
    b.answer("<Return>");
    let file = b.directory.join("down/a b.txt");
    b.until("the file", || fs::read_to_string(&file).is_ok_and(|t| t == "content"));
    // The page is still there.
    b.wait("{title}", "in");
    b.ok(&format!("print {}", b.directory.join("p.pdf").display()));
    b.until("the PDF", || fs::read(b.directory.join("p.pdf")).is_ok_and(|t| t.starts_with(b"%PDF")));

    b.open("a", "/popup", "refused");
    assert_eq!(b.get("{total}"), "1");
    b.ok("hint");
    std::thread::sleep(Duration::from_millis(400));
    b.ok("keys a");
    b.wait("{total} {title}", "2 Second");
}

#[test]
#[ignore = "needs the engine"]
fn encryption_first() {
    let mut b = Browser::start("");
    // All names lead to our server, which cannot encrypt.
    let map = format!("--host-resolver-rules=\"MAP *.example 127.0.0.1:{}\"", b.server.port);
    b.write("config/config", &format!("set lists.update false\nset start-page about:blank\nset engine.flags {map}\n"));
    b.again(|b| b.ok("quit"));
    // Even while the start page is still loading.
    b.ok("open http://old.example/old");
    b.wait("{mode}", "question");
    assert!(b.server.asked("/old").is_empty());
    b.answer("y");
    b.wait("{title} {url}", "Old http://old.example/old");
    b.ok("open https://other.example/old");
    b.wait("{mode} {progress} {url}", "  https://other.example/old");
    b.js_is("document.body.innerText.includes('https://other.example/old')", json!(true));
    // A link to such a page, while the one with the link is still loading.
    b.open("a", "/busy", "Busy");
    b.ok("hint");
    std::thread::sleep(Duration::from_millis(400));
    b.ok("keys a");
    b.wait("{mode} {url}", &format!("question {}", b.server.url("a", "/busy")));
    b.answer("y");
    b.wait("{title} {url}", "Old http://third.example/old");
}

#[test]
#[ignore = "needs the engine"]
fn tabs_and_windows() {
    let mut b = Browser::start("set download.ask false");
    let state = "{index}/{total} {title}";
    b.open("a", "/", "Home");
    b.ok("text select-all");
    b.ok("text copy");
    b.until("the copy", || b.get("{clipboard}").contains("text again"));
    b.ok("tab-clone --background");
    b.wait(state, "1/2 Home");
    b.ok(&format!("open --tab {}", b.server.url("b", "/second")));
    b.wait("{title}", "Second");
    let place = b.get("{index}/{total}");
    b.ok("tab-move 1");
    b.wait(state, "1/3 Second");
    b.ok("tab-next");
    b.wait(state, "2/3 Home");
    b.ok("tab-previous");
    b.ok("tab-select Home");
    b.wait("{title}", "Home");
    b.ok("tab-select last");
    b.wait(state, "1/3 Second");
    b.ok("tab-only");
    b.wait(state, "1/1 Second");
    assert!(place.ends_with("/3"));
    b.ok("tab-reopen");
    b.wait("{total} {title}", "2 Home");
    b.ok("tab-detach");
    b.wait(state, "1/1 Home");
    // The page survives that.
    b.ok("scroll bottom");
    b.wait("{scroll}", "end");
    b.ok("window-close");
    b.wait(state, "1/1 Second");

    // Addresses made from others.
    b.ok(&format!("open {}", b.server.url("a", "/who?x=7")));
    b.wait("{progress}{host}", "a.localhost");
    b.ok("increment");
    b.until("the next one", || b.get("{url}").ends_with("?x=8"));
    b.ok("decrement 3");
    b.until("an older one", || b.get("{url}").ends_with("?x=5"));
    // First without what follows the path.
    b.ok("up");
    b.until("the same path", || b.get("{url}").ends_with("/who"));
    b.ok("up");
    b.wait("{title}", "Home");

    b.ok("view-source");
    b.until("the source", || b.get("{url}").starts_with("view-source:"));
    b.js_is("document.body.innerText.includes('<title>Home</title>')", json!(true));
    b.ok("tab-close");
    b.wait("{title}", "Home");

    // Pages only fill the screen after a key or a click.
    b.ok("js --page document.onkeydown = () => document.body.requestFullscreen()");
    b.js_is("1", json!(1));
    b.ok("press x");
    b.js_is("document.fullscreenElement?.localName ?? ''", json!("body"));
    b.ok("escape");
    b.js_is("document.fullscreenElement?.localName ?? ''", json!(""));
    b.ok("fullscreen");
    b.ok("fullscreen");

    b.ok("hint all hover");
    std::thread::sleep(Duration::from_millis(400));
    b.ok("keys a");
    b.js_is("document.querySelector('a').matches(':hover')", json!(true));
    b.ok("zoom 150 ;; toggle web.smooth-scrolling");
    b.wait("{zoom}", "150%");
    b.ok("repeat 2 zoom out");
    b.until("a smaller page", || b.get("{zoom}") != "150%");

    let file = b.directory.join("page.html").display().to_string();
    b.ok(&format!("save --format=html {file}"));
    b.until("the file", || fs::read_to_string(&file).is_ok_and(|t| t.contains("some text to find")));
    let file = b.directory.join("page.pdf").display().to_string();
    b.ok(&format!("print {file}"));
    b.until("the PDF", || fs::read(&file).is_ok_and(|t| t.starts_with(b"%PDF")));
    b.ok(&format!("download {}", b.server.url("a", "/file")));
    b.until("the download", || fs::read_to_string(b.directory.join("down/a b.txt")).is_ok_and(|t| t == "content"));
}

#[test]
#[ignore = "needs the engine"]
fn files_to_edit() {
    let mut b = Browser::start("set editor sh -c 'cat \"$0.new\" > \"$0\"' {file}\nset search.s http://a.localhost/?q={}\nalias later-me later 0.1");
    let config = b.directory.join("config");
    let file = |name: &str| fs::read_to_string(config.join(name)).unwrap_or_default();
    b.open("a", "/", "Home");
    b.ok("bookmark-add --folder=News/Daily");
    b.until("the bookmark", || file("bookmarks").contains(&b.server.url("a", "/")) && file("bookmarks").contains("Daily"));
    // A change by another program is noticed.
    let more = format!("{}\nhttps://new.example/ Added by hand\n", file("bookmarks").trim_end());
    fs::write(config.join("bookmarks"), more).unwrap();
    b.ok("open browser:bookmarks");
    std::thread::sleep(Duration::from_millis(500));
    b.ok("reload");
    b.js_is("document.body.innerText.includes('Added by hand')", json!(true));

    let rule = "a.localhost * inline-script block";
    b.write("config/rules.new", &format!("{rule}\n"));
    b.ok("edit rules");
    b.until("the rules", || file("rules").contains(rule));
    b.open("a", "/script", "no script");

    let old = file("config");
    b.write("config/config.new", &format!("{old}\nbind Xx message from the file\nset tab.text old\nnonsense\n"));
    b.ok("edit config");
    b.until("the mistake", || b.get("{message}").contains("nonsense"));
    b.ok("keys Xx");
    b.wait("{message}", "from the file");
    b.ok("set --save tab.text new");
    assert!(file("config").contains("set tab.text new") && !file("config").contains("set tab.text old"));
    b.ok("later-me message after a while");
    b.wait("{message}", "after a while");
}

/// Needs the internet, as the real lists are downloaded. Without it: `--skip network`.
#[test]
#[ignore = "needs the engine and the network"]
fn network_filter_lists() {
    let b = Browser::start("");
    b.ok("lists-update --force");
    let start = Instant::now();
    while !b.get("{message}").starts_with("updated") {
        assert!(start.elapsed() < Duration::from_secs(120), "{}", b.get("{message}"));
        std::thread::sleep(Duration::from_millis(300));
    }
    let size: u64 = fs::read_dir(b.directory.join("data/rules/lists")).unwrap().flatten().map(|f| f.metadata().unwrap().len()).sum();
    println!("{}, {size} bytes", b.get("{message}"));
    assert!(size > 2_000_000);
    // They are in use.
    b.open("a", "/", "Home");
    b.ok("js --page Object.assign(new Image(), {src: 'https://securepubads.g.doubleclick.net/x.png'})");
    b.wait("{blocked}", "1 blocked");
}

/// Depends on how the distribution has built the engine. For others: `--skip distribution`.
#[test]
#[ignore = "needs the engine of Alpine"]
fn distribution_has_formats_of_videos() {
    let mut b = Browser::start("");
    b.open("a", "/", "Home");
    let all = b.js("['avc1.42E01E, mp4a.40.2', 'av01.0.05M.08, opus'].map(c => MediaSource.isTypeSupported(`video/mp4; codecs=\"${c}\"`)).concat(MediaSource.isTypeSupported('video/webm; codecs=\"vp9, opus\"'))");
    assert_eq!(all, json!([true, true, true]), "H.264 with AAC, AV1, VP9");
}
