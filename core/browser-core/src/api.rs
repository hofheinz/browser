//! The engine as one function of bytes, for clients in other languages. Texts are UTF-8. Arguments
//! that occur for every request are separated by lines, all others are JSON.

use crate::bookmarks;
use crate::engine::{Engine, affects_filters};
use crate::host;
use crate::policy::{Incoming, Location};
use crate::storage::{Account, Http, HttpRequest, HttpResponse};
use crate::store::Change;
use crate::switches::{DEFINITIONS, Kind};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

/// Calls a method. Errors are texts for the user.
pub fn call(engine: &Engine, method: &str, argument: &[u8], http: Option<&dyn Http>) -> Result<Vec<u8>, String> {
    let text = || std::str::from_utf8(argument).map_err(|e| e.to_string());
    let http = || http.ok_or("no network".to_string());
    let json = |v: Value| Ok(v.to_string().into_bytes());
    let done = || Ok(Vec::new());
    match method {
        // Requests and pages.
        "check" => {
            let t = text()?;
            let [page, url, method, main, headers] = fields(t)?;
            let a = engine.check(&Incoming { page, url, method, main_frame: main == "1", headers });
            Ok(answer(a))
        }
        "popup" => {
            let [opener, url] = fields(text()?)?;
            Ok(answer(engine.check_popup(opener, url)))
        }
        "plan" => to_json(&engine.plan(text()?)),
        "frame" => {
            let [tab, href, origin, top] = fields(text()?)?;
            to_json(&engine.frame(&Location { tab, href, origin, top }))
        }
        "generic" => {
            let [tab, href, origin, top, found] = fields(text()?)?;
            let (classes, ids): (Vec<String>, Vec<String>) = parse(found.as_bytes())?;
            to_json(&engine.generic(&Location { tab, href, origin, top }, &classes, &ids))
        }
        "page-script" => {
            let [bridge, token] = fields(text()?)?;
            Ok(Engine::page_script(bridge, token).into_bytes())
        }

        // Settings.
        "apply" => done_after(engine.apply(&parse::<Vec<Change>>(argument)?)),
        "apply-temporarily" => done_after(engine.apply_temporarily(&parse::<Vec<Change>>(argument)?)),
        "temporary" => to_json(&engine.store().temporary()),
        "clear-temporary" => {
            engine.clear_temporary();
            done()
        }
        "keep-temporary" => {
            engine.keep_temporary();
            done()
        }
        "get" => {
            let store = engine.store();
            let records: Map<String, Value> = store.records().list(text()?).map(|(k, v)| (k.into(), v.clone())).collect();
            json(Value::Object(records))
        }
        "site" => json(engine.store().site_view(text()?)),
        // One line per URL, with its registrable domain (or IP address).
        "sites-of" => Ok(text()?.lines().map(|u| host::site(host::of_url(u).unwrap_or(""))).collect::<Vec<_>>().join("\n").into_bytes()),
        "sites" => json(json!(engine.store().sites())),
        "switches" => json(definitions()),
        "rules" => Ok(engine.store().rules_text().into_bytes()),
        "set-rules" => match engine.set_rules_text(text()?) {
            Ok(()) => json(json!([])),
            Err(errors) => to_json(&errors),
        },
        "user-filters" => Ok(engine.store().user_filters().into_bytes()),
        "set-user-filters" => {
            engine.set_user_filters(text()?);
            done()
        }
        "import" => {
            #[derive(Deserialize)]
            struct Options {
                #[serde(default)]
                replace: bool,
                #[serde(default)]
                dry_run: bool,
            }
            let [options, snapshot] = fields(text()?)?;
            let options: Options = parse(options.as_bytes())?;
            to_json(&engine.import(snapshot, options.replace, options.dry_run).map_err(|e| e.to_string())?)
        }
        "export" => Ok(engine.store().export().into_bytes()),
        // Bookmarks.
        "bookmarks" => to_json(&bookmarks::list(&engine.store())),
        "edit-bookmarks" => to_json(&engine.edit_bookmarks(&parse(argument)?)?),
        "import-bookmarks" => to_json(&engine.import_bookmarks(&String::from_utf8_lossy(argument))?),
        "export-bookmarks" => Ok(bookmarks::export(&engine.store()).into_bytes()),
        "save" => done_after(engine.save().map_err(|e| e.to_string())),
        "notices" => json(json!(engine.take_notices())),
        "device" => Ok(engine.device().into()),

        // Filter lists.
        "lists" => to_json(&engine.list_status()),
        "missing-lists" => json(json!(engine.is_missing_lists())),
        "update-lists" => to_json(&engine.update_lists(http()?, argument == b"force")),
        "compile" => json(json!(engine.compile_if_needed())),

        // Synchronisation.
        "sync-pending" => json(json!(engine.sync_pending())),
        "sync-devices" => json(engine.sync_devices()),
        "sync-requests" => json(json!(engine.sync_requests())),
        "sharing" => json(engine.sharing()),
        "set-kind" => done_after(engine.set_kind(text()?)),
        "share" => {
            let [group, share] = fields(text()?)?;
            json(json!(engine.share(group, parse(json!(share).to_string().as_bytes())?)?))
        }
        "sync-places" | "sync-connect" | "sync-password" | "sync" => {
            #[derive(Deserialize)]
            struct Argument {
                account: Account,
                #[serde(default)]
                key: String,
                password: Option<String>,
            }
            let a: Argument = parse(argument)?;
            let (http, account) = (http()?, &a.account);
            let password = a.password.as_deref();
            let e = |e: crate::engine::EngineError| e.to_string();
            match method {
                "sync-places" => to_json(&engine.sync_places(http, account).map_err(e)?),
                "sync-connect" => to_json(&engine.sync_connect(http, account, password.unwrap_or("")).map_err(e)?),
                "sync-password" => done_after(engine.sync_change_password(http, account, &a.key, password).map_err(e)),
                _ => {
                    let report = engine.sync(http, account, &a.key).map_err(e)?;
                    let mut v = json!(report);
                    v["affects_filters"] = affects_filters(&report.changed).into();
                    json(v)
                }
            }
        }
        _ => Err(format!("unknown method {method}")),
    }
}

fn done_after(result: Result<(), String>) -> Result<Vec<u8>, String> {
    result.map(|()| Vec::new())
}

fn to_json(value: &impl serde::Serialize) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|e| e.to_string())
}

fn parse<T: DeserializeOwned>(json: &[u8]) -> Result<T, String> {
    serde_json::from_slice(json).map_err(|e| e.to_string())
}

/// Splits into N lines, the last of which contains the rest.
fn fields<const N: usize>(text: &str) -> Result<[&str; N], String> {
    text.splitn(N, '\n').collect::<Vec<_>>().try_into().map_err(|_| "missing argument".into())
}

/// JSON, then, if a replacement is to be sent, a line break and its content.
fn answer(a: crate::policy::Answer) -> Vec<u8> {
    let mut head = json!({"block": a.block, "kind": a.kind.as_str()});
    if let Some(reason) = &a.reason {
        head["reason"] = json!(reason);
    }
    if let Some(url) = &a.rewritten {
        head["rewritten"] = url.as_str().into();
    }
    if let Some(r) = &a.replacement {
        head["mime"] = r.mime.as_str().into();
    }
    let mut out = head.to_string().into_bytes();
    if let Some(r) = a.replacement {
        out.push(b'\n');
        out.extend(r.body);
    }
    out
}

fn definitions() -> Value {
    DEFINITIONS
        .iter()
        .map(|d| {
            let (kind, values) = match d.kind {
                Kind::Bool => ("bool", json!(["false", "true"])),
                Kind::OneOf(values) => ("one-of", json!(values)),
                Kind::Number { min, max } => ("number", json!([min, max])),
                Kind::Name => ("name", json!([])),
            };
            json!({"name": d.name, "kind": kind, "values": values, "builtin": d.builtin})
        })
        .collect()
}

/// A request as bytes: JSON, a line break, the content.
pub fn encode_request(r: &HttpRequest) -> Vec<u8> {
    let mut out = json!({"method": r.method, "url": r.url, "headers": r.headers, "limit": r.limit}).to_string().into_bytes();
    out.push(b'\n');
    out.extend(&r.body);
    out
}

/// The answer in the same form, or `{"error": "..."}`.
pub fn decode_response(data: &[u8]) -> Result<HttpResponse, String> {
    #[derive(Deserialize)]
    struct Head {
        #[serde(default)]
        status: u16,
        #[serde(default)]
        headers: Vec<(String, String)>,
        error: Option<String>,
    }
    let end = data.iter().position(|b| *b == b'\n').unwrap_or(data.len());
    let head: Head = parse(&data[..end])?;
    match head.error {
        Some(e) => Err(e),
        None => Ok(HttpResponse { status: head.status, headers: head.headers, body: data.get(end + 1..).unwrap_or_default().into() }),
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_session() {
        let directory = std::env::temp_dir().join(format!("browser-core-api-{}", crate::vault::new_device_id()));
        let engine = Engine::open(&directory, &[]).unwrap();
        let text = |m: &str, a: &str| call(&engine, m, a.as_bytes(), None).map(|r| String::from_utf8(r).unwrap());
        let value = |m: &str, a: &str| serde_json::from_str::<Value>(&text(m, a).unwrap()).unwrap();

        assert_eq!(value("plan", "https://a.example/")["cookies"], "session");
        text("apply", r#"[{"c":"switch","k":"cookies: a.example","v":"allow"},{"c":"setting","k":"home","v":"https://h.example/"}]"#).unwrap();
        assert_eq!(value("plan", "https://a.example/")["cookies"], "allow");
        assert_eq!(text("sites-of", "https://x.a.example/1\nabout:blank\nhttp://127.0.0.1:80/").unwrap(), "a.example\n\n127.0.0.1");
        assert_eq!(value("get", "setting")["home"], "https://h.example/");
        assert!(text("apply", r#"[{"c":"switch","k":"cookies: a.example","v":"maybe"}]"#).is_err());
        assert_eq!(text("rules", "").unwrap(), "cookies: a.example allow\n");
        assert_eq!(value("set-rules", "x y")[0]["line"], 1);
        assert_eq!(value("set-rules", "a.example b.example * block"), json!([]));

        let a = value("check", "https://a.example/\nhttps://b.example/x.png\nGET\n0\nAccept: image/webp\nReferer: https://a.example/");
        assert_eq!(a, json!({"block": true, "kind": "image", "reason": {"rule": "a.example b.example * block"}}));

        text("set-user-filters", "||r.example^$script,redirect=noopjs\n##.ad").unwrap();
        assert_eq!(value("compile", ""), true);
        let a = call(&engine, "check", b"https://a.example/\nhttps://r.example/x.js\nGET\n0\nAccept: */*", None).unwrap();
        let (head, body) = a.split_at(a.iter().position(|b| *b == b'\n').unwrap());
        assert_eq!(serde_json::from_slice::<Value>(head).unwrap()["mime"], "text/javascript");
        assert!(body.len() > 5);
        let frame = "https://a.example/\nhttps://a.example/\nhttps://a.example\n";
        assert_eq!(value("frame", frame)["filter"], true);
        assert_eq!(value("generic", &format!("{frame}\n[[\"ad\",\"x\"],[]]")), json!([".ad"]));

        let snapshot = text("export", "").unwrap();
        assert_eq!(value("import", &format!("{{\"dry_run\":true}}\n{snapshot}"))["errors"], json!([]));
        assert!(value("switches", "").as_array().unwrap().iter().any(|d| d["name"] == "zoom" && d["values"] == json!([30, 300])));
        assert_eq!(text("update-lists", ""), Err("no network".into()));
        assert!(text("nonsense", "").is_err());
        let id = value("edit-bookmarks", r#"{"op":"add","title":"T","url":"https://a.example/"}"#);
        assert_eq!(value("bookmarks", ""), json!([{"id": id, "title": "T", "url": "https://a.example/", "parent": null, "depth": 0}]));
        assert_eq!(value("import-bookmarks", &text("export-bookmarks", "").unwrap()), json!({"added": 0, "skipped": 1}));
        assert!(call(&engine, "plan", b"\xff", None).is_err());
        text("save", "").unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn requests_as_bytes() {
        let r = HttpRequest { method: "PUT", url: "https://x/".into(), headers: vec![("A".into(), "ä\"".into())], body: b"1\n2".to_vec(), limit: 3 };
        let e = encode_request(&r);
        assert!(e.starts_with(b"{\"method\":\"PUT\"") && e.ends_with(b"}\n1\n2"));
        let ok = decode_response(b"{\"status\":200,\"headers\":[[\"ETag\",\"x\"]]}\na\nb").unwrap();
        assert_eq!((ok.status, ok.header("etag"), ok.body.as_slice()), (200, Some("x"), b"a\nb".as_slice()));
        assert_eq!(decode_response(b"{\"error\":\"offline\"}"), Err("offline".into()));
        assert_eq!(decode_response(b"{\"status\":204}").unwrap().body, b"");
    }
}
