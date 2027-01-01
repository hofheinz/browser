//! Requests of the browser itself, for filter lists and synchronisation: with the `curl` library of
//! the system, or a folder instead of a server.

use browser_core::storage::{Http, HttpRequest, HttpResponse};
use browser_core::sync::RemoteFile;
use crate::config;
use curl::easy::{Easy, HttpVersion, List};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

pub struct Network;

impl Http for Network {
    fn send(&self, r: &HttpRequest) -> Result<HttpResponse, String> {
        if let Some(path) = r.url.strip_prefix('/') {
            return folder(&Path::new("/").join(path), r);
        }
        web(r).map_err(|e| e.extra_description().map_or_else(|| e.description().to_string(), str::to_string))
    }
}

fn web(r: &HttpRequest) -> Result<HttpResponse, curl::Error> {
    let mut easy = Easy::new();
    easy.url(&r.url)?;
    easy.custom_request(r.method)?;
    easy.nobody(r.method == "HEAD")?;
    easy.follow_location(false)?;
    // The library of the system need not support it.
    let _ = easy.http_version(HttpVersion::V2TLS);
    easy.accept_encoding("")?;
    easy.connect_timeout(Duration::from_secs(30))?;
    // Slow is fine, standing still is not.
    easy.low_speed_limit(10)?;
    easy.low_speed_time(Duration::from_secs(60))?;
    easy.signal(false)?;
    let mut headers = List::new();
    // No need to wait for the consent of the server.
    headers.append("Expect:")?;
    let has = |name: &str| r.headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name));
    if !has("Content-Type") {
        headers.append("Content-Type:")?;
    }
    for (name, value) in &r.headers {
        // Nothing may begin a new line there.
        let clean = |t: &str| t.replace(['\r', '\n', '\0'], " ");
        headers.append(&format!("{}: {}", clean(name), clean(value)))?;
    }
    easy.http_headers(headers)?;
    let has_body = !r.body.is_empty() || matches!(r.method, "PUT" | "POST");
    if has_body {
        easy.upload(true)?;
        easy.in_filesize(r.body.len() as u64)?;
        // `upload` has changed it.
        easy.custom_request(r.method)?;
    }
    let (mut response, mut body) = (HttpResponse::default(), r.body.as_slice());
    let mut is_too_large = false;
    let result = {
        let mut transfer = easy.transfer();
        transfer.read_function(|into| Ok(body.read(into).unwrap_or(0)))?;
        transfer.header_function(|line| {
            let line = String::from_utf8_lossy(line);
            if line.starts_with("HTTP/") {
                // Answers before the real one, such as 100.
                response.headers.clear();
            } else if let Some((name, value)) = line.split_once(':') {
                response.headers.push((name.trim().into(), value.trim().into()));
            }
            true
        })?;
        transfer.write_function(|data| {
            is_too_large |= response.body.len() + data.len() > r.limit;
            if is_too_large {
                return Ok(0);
            }
            response.body.extend_from_slice(data);
            Ok(data.len())
        })?;
        transfer.perform()
    };
    if is_too_large {
        let mut e = curl::Error::new(63);
        e.set_extra("the answer is too large".into());
        return Err(e);
    }
    result?;
    response.status = easy.response_code()? as u16;
    Ok(response)
}

/// A folder on this computer that something else copies to other devices, as the shared core
/// expects it (`storage.rs`, `Folder`).
fn folder(directory: &Path, r: &HttpRequest) -> Result<HttpResponse, String> {
    let fail = |e: std::io::Error| format!("{}: {e}", directory.display());
    let name = r.headers.iter().find(|(n, _)| n == "Name").map_or("", |(_, v)| v.as_str());
    let answer = |status, body| Ok(HttpResponse { status, headers: Vec::new(), body });
    if r.method == "LIST" {
        let mut files = Vec::new();
        for entry in fs::read_dir(directory).map_err(fail)? {
            let entry = entry.map_err(fail)?;
            let data = entry.metadata().map_err(fail)?;
            let Ok(name) = entry.file_name().into_string() else { continue };
            if data.is_file() {
                let time = data.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).unwrap_or_default();
                files.push(RemoteFile { name, tag: format!("{} {}", data.len(), time.as_nanos()) });
            }
        }
        return answer(200, serde_json::to_vec(&files).map_err(|e| e.to_string())?);
    }
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')) || name.starts_with('.') {
        return Err(format!("\"{name}\" cannot be the name of a file there"));
    }
    let path: PathBuf = directory.join(name);
    match r.method {
        "GET" => match fs::read(&path) {
            Ok(body) => answer(200, body),
            Err(e) if e.kind() == ErrorKind::NotFound => answer(404, Vec::new()),
            Err(e) => Err(fail(e)),
        },
        "PUT" => {
            if !directory.is_dir() {
                return Err(format!("{}: this folder does not exist", directory.display()));
            }
            config::write(&path, &r.body).map_err(fail).and_then(|()| answer(200, Vec::new()))
        }
        "DELETE" => match fs::remove_file(&path) {
            Ok(()) => answer(200, Vec::new()),
            Err(e) if e.kind() == ErrorKind::NotFound => answer(404, Vec::new()),
            Err(e) => Err(fail(e)),
        },
        _ => answer(405, Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::storage::{Account, Kind, StorageError};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// Answers one request with a fixed text and returns what was asked.
    fn exchange(answer: &'static str, request: HttpRequest) -> (Result<HttpResponse, String>, String) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let url = format!("http://{address}{}", request.url);
        let thread = std::thread::spawn(move || {
            let (stream, _) = server.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut text = String::new();
            while !text.ends_with("\r\n\r\n") {
                if reader.read_line(&mut text).unwrap() == 0 {
                    return text;
                }
            }
            let length = text.lines().find_map(|l| l.strip_prefix("Content-Length: ")?.parse().ok()).unwrap_or(0);
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let _ = (&stream).write_all(answer.as_bytes());
            text + &String::from_utf8(body).unwrap()
        });
        // The proxy of the environment is for others.
        let result = web(&HttpRequest { url, ..request }).map_err(|e| e.extra_description().unwrap_or(e.description()).to_string());
        // In case nothing has arrived there.
        let _ = std::net::TcpStream::connect(address);
        (result, thread.join().unwrap())
    }

    fn request(method: &'static str, body: &str) -> HttpRequest {
        HttpRequest { method, url: "/x".into(), headers: vec![("X-A".into(), "b\r\nX-C: d".into())], body: body.into(), limit: 1000 }
    }

    #[test]
    fn requests() {
        let (r, seen) = exchange("HTTP/1.1 207 Multi-Status\r\nETag: \"1\"\r\nContent-Length: 2\r\n\r\nok", request("PROPFIND", "<x/>"));
        let r = r.unwrap();
        assert_eq!((r.status, r.header("etag"), r.body.as_slice()), (207, Some("\"1\""), &b"ok"[..]));
        assert!(seen.starts_with("PROPFIND /x HTTP/1.1\r\n") && seen.ends_with("\r\n\r\n<x/>") && seen.contains("X-A: b  X-C: d\r\n"), "{seen}");
        assert!(!seen.contains("Expect") && !seen.contains("User-Agent"), "{seen}");
        let (r, seen) = exchange("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n", request("GET", ""));
        assert_eq!(r.unwrap().status, 302);
        assert!(!seen.contains("Content-"), "{seen}");
        let (r, seen) = exchange("HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n", request("PUT", ""));
        assert_eq!(r.unwrap().status, 201);
        assert!(seen.contains("Content-Length: 0"), "{seen}");
        let (r, _) = exchange("HTTP/1.1 200 OK\r\n\r\n", HttpRequest { limit: 0, ..request("GET", "") });
        assert_eq!(r.unwrap().body, b"");
    }

    #[test]
    fn too_large() {
        let (r, _) = exchange("HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n12345", HttpRequest { limit: 4, ..request("GET", "") });
        assert_eq!(r.unwrap_err(), "the answer is too large");
    }

    #[test]
    fn folders() {
        let directory = std::env::temp_dir().join(format!("browser-folder-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let account = Account { kind: Kind::Folder, url: directory.display().to_string(), ..Account::default() };
        let storage = account.open(&Network).unwrap();
        storage.create("vault.json", b"1").unwrap();
        assert_eq!(storage.create("vault.json", b"2"), Err(StorageError::Exists));
        let before = storage.list().unwrap();
        storage.put("vault.json", b"3").unwrap();
        assert_eq!(storage.get("vault.json").unwrap(), b"3");
        assert!(before[0].name == "vault.json" && before[0].tag != storage.list().unwrap()[0].tag);
        assert!(storage.get("../x").is_err());
        storage.delete("vault.json").unwrap();
        assert!(storage.list().unwrap().is_empty());
        drop(storage);
        fs::remove_dir_all(&directory).unwrap();
        assert!(account.open(&Network).unwrap().list().is_err());
    }
}
