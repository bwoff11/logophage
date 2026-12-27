#![cfg_attr(windows, windows_subsystem = "windows")]
mod catalog;
mod search;
use anyhow::{Context, Result, bail};
use nou::Book;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Duration,
};

const POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";
fn fonts() -> &'static [u8] {
    static FONTS: OnceLock<Vec<u8>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut names = db
            .faces()
            .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
            .collect::<Vec<_>>();
        names.sort_by_cached_key(|s| s.to_lowercase());
        names.dedup();
        serde_json::to_vec(&names).unwrap()
    })
}
struct Edition {
    path: PathBuf,
    header: Value,
    scans: OnceLock<bool>,
}

// Browsing covers must not retain a parsed copy of every book on the shelf.
struct Library {
    editions: Vec<Edition>,
    current: Mutex<Option<(usize, Book)>>,
}

#[derive(serde::Serialize)]
struct Pages<'a> {
    records: &'a [Value],
    dimensions: BTreeMap<&'a str, (u64, u64)>,
}

impl<'a> From<&'a Book> for Pages<'a> {
    fn from(book: &'a Book) -> Self {
        let dimensions = book
            .assets
            .iter()
            .map(|(id, asset)| {
                (
                    id.as_str(),
                    (
                        asset.meta["width"].as_u64().unwrap(),
                        asset.meta["height"].as_u64().unwrap(),
                    ),
                )
            })
            .collect();
        Self {
            records: &book.records,
            dimensions,
        }
    }
}
impl Library {
    fn google(&self, body: &[u8]) -> Result<(Vec<u8>, &'static str)> {
        anyhow::ensure!(body.len() <= 16384, "selection too large");
        let data: Value = serde_json::from_slice(body)?;
        search::search(
            data["browser"].as_str().context("missing browser")?,
            data["text"].as_str().context("missing selection")?,
        )?;
        Ok((b"{}".to_vec(), "application/json"))
    }
    fn list(folder: &Path) -> Vec<Edition> {
        let mut items = vec![];
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|ty| ty.is_file())
                || !path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("nou"))
            {
                continue;
            }
            let Ok(header) = Book::header(&path) else {
                continue;
            };
            items.push(Edition {
                path,
                header,
                scans: OnceLock::new(),
            });
        }
        items
    }
    fn from_dir(folder: &Path) -> Self {
        let mut items = Self::list(folder);
        // Keep prior editions available for citations outside the active shelf.
        // Only explicitly archived editions of the same work can supply progress.
        let previous = folder.join("previous");
        if previous.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            let mut history = Self::list(&previous);
            history.sort_by_cached_key(|e| {
                std::cmp::Reverse(e.path.metadata().and_then(|m| m.modified()).ok())
            });
            let mut by_work: HashMap<&str, Vec<Value>> = HashMap::new();
            for old in &history {
                by_work
                    .entry(old.header["work"].as_str().unwrap())
                    .or_default()
                    .push(old.header["id"].clone());
            }
            // A file may still be open in another window. Suppress its archived
            // copy only when a replacement for that work is actually present.
            let archived = |item: &Edition| {
                by_work
                    .get(item.header["work"].as_str().unwrap())
                    .is_some_and(|ids| ids.contains(&item.header["id"]))
            };
            let updated: HashSet<_> = items
                .iter()
                .filter(|item| !archived(item))
                .map(|item| item.header["work"].as_str().unwrap().to_owned())
                .collect();
            items.retain(|item| {
                !archived(item) || !updated.contains(item.header["work"].as_str().unwrap())
            });
            for item in &mut items {
                if !archived(item) {
                    if let Some(ids) = by_work.get(item.header["work"].as_str().unwrap()) {
                        item.header["history"] = Value::Array(ids.clone());
                    }
                }
            }
        }
        items.sort_by_cached_key(|e| e.header["title"].as_str().unwrap().to_lowercase());
        Self {
            editions: items,
            current: Mutex::new(None),
        }
    }
    fn route(&self, path: &str) -> Result<(Vec<u8>, &'static str)> {
        let answer = match path {
            "/" => (
                include_bytes!("../index.html").to_vec(),
                "text/html; charset=utf-8",
            ),
            "/reader.js" => (
                include_bytes!("../reader.js").to_vec(),
                "text/javascript; charset=utf-8",
            ),
            "/library.js" => (
                include_bytes!("../library.js").to_vec(),
                "text/javascript; charset=utf-8",
            ),
            "/style.css" => (
                include_bytes!("../style.css").to_vec(),
                "text/css; charset=utf-8",
            ),
            "/mark.svg" => (include_bytes!("../mark.svg").to_vec(), "image/svg+xml"),
            "/alive" => (b"Logophage/0.1".to_vec(), "text/plain"),
            "/fonts" => (fonts().to_vec(), "application/json"),
            "/browsers" => (serde_json::to_vec(&search::browsers())?, "application/json"),
            "/scans" => {
                let items = self
                    .editions
                    .iter()
                    .map(|e| {
                        *e.scans
                            .get_or_init(|| catalog::has_scans(&e.path).unwrap_or(false))
                    })
                    .collect::<Vec<_>>();
                (serde_json::to_vec(&items)?, "application/json")
            }
            p if p.starts_with("/inspect/") => {
                let index = p["/inspect/".len()..].parse::<usize>()?;
                let edition = self.editions.get(index).context("unknown book")?;
                (
                    serde_json::to_vec(&catalog::inspect(&edition.path)?)?,
                    "application/json",
                )
            }
            "/library" => (
                serde_json::to_vec(&self.editions.iter().map(|i| &i.header).collect::<Vec<_>>())?,
                "application/json",
            ),
            _ => {
                let mut parts = path
                    .strip_prefix("/book/")
                    .context("unknown route")?
                    .split('/');
                let index = parts.next().context("missing index")?.parse::<usize>()?;
                let e = self.editions.get(index).context("unknown book")?;
                let key = parts.next();
                if parts.next().is_some() {
                    bail!("unknown resource");
                }
                let mut current = self
                    .current
                    .lock()
                    .map_err(|_| anyhow::anyhow!("book unavailable"))?;
                if current.as_ref().is_none_or(|(i, _)| *i != index) {
                    if let Some(id) = key {
                        if e.header["cover"] == id {
                            drop(current);
                            return Book::preview(&e.path, id);
                        }
                    }
                    *current = Some((index, Book::open(&e.path)?));
                }
                let book = &current.as_ref().unwrap().1;
                match key {
                    None => (serde_json::to_vec(&Pages::from(book))?, "application/json"),
                    Some(id) => book.image(id)?,
                }
            }
        };
        Ok(answer)
    }
}

#[cfg(windows)]
fn window(library: Library) -> Result<()> {
    use tao::{
        dpi::LogicalSize,
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoop},
        window::WindowBuilder,
    };
    let events = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Logophage")
        .with_inner_size(LogicalSize::new(1330., 900.))
        .with_min_inner_size(LogicalSize::new(420., 460.))
        .build(&events)?;
    let dir = PathBuf::from(env::var_os("LOCALAPPDATA").context("Missing LOCALAPPDATA")?)
        .join("Logophage/WebView");
    let mut context = wry::WebContext::new(Some(dir));
    let view = wry::WebViewBuilder::new_with_web_context(&mut context)
        .with_custom_protocol("nou".into(), move |_, req| {
            let result = if req.method() == "POST" && req.uri().path() == "/search" {
                library.google(req.body())
            } else {
                library.route(req.uri().path())
            };
            let (status, body, mime) = match result {
                Ok((body, mime)) => (200, body, mime),
                Err(_) => (404, Vec::new(), "text/plain"),
            };
            wry::http::Response::builder()
                .status(status)
                .header("Content-Type", mime)
                .header("Content-Security-Policy", POLICY)
                .header("X-Content-Type-Options", "nosniff")
                .header("Cache-Control", "no-store")
                .body(body.into())
                .unwrap()
        })
        .with_navigation_handler(|url| {
            url.starts_with("nou://localhost/") || url.starts_with("http://nou.localhost/")
        })
        .with_url("nou://localhost/")
        .build(&window)?;
    events.run(move |event, _, flow| {
        let _ = (&view, &window, &context);
        *flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *flow = ControlFlow::Exit;
        }
    });
}

// A browser tab can close while its local reader is still waiting for requests.
// Reuse that reader on relaunch, but never open an unrelated service on this port.
fn reader_running(addr: std::net::SocketAddr) -> std::io::Result<bool> {
    use std::io::{Read, Write};
    let timeout = Duration::from_secs(2);
    let mut stream = std::net::TcpStream::connect_timeout(&addr, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    write!(
        stream,
        "GET /alive HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )?;
    let mut reply = String::new();
    stream.take(4096).read_to_string(&mut reply)?;
    Ok(reply
        .split_once("\r\n\r\n")
        .is_some_and(|(head, body)| head.starts_with("HTTP/1.1 200 ") && body == "Logophage/0.1"))
}

fn serve(library: Library, port: u16, open: bool) -> Result<()> {
    use tiny_http::{Header, Method, Response, Server};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let listener = match std::net::TcpListener::bind(addr) {
        Ok(listener) => listener,
        Err(e)
            if open
                && e.kind() == std::io::ErrorKind::AddrInUse
                && reader_running(addr).unwrap_or(false) =>
        {
            return search::open_default(&format!("http://{addr}"));
        }
        Err(e) => return Err(e.into()),
    };
    let host = listener.local_addr()?.to_string();
    let server = Server::from_listener(listener, None).map_err(|e| anyhow::anyhow!("{e}"))?;
    let url = format!("http://{host}");
    if open {
        search::open_default(&url)?;
    }
    println!("{url}");
    while let Some(mut req) = server.recv_timeout(Duration::from_secs(600))? {
        let header = |key: &'static str| {
            req.headers()
                .iter()
                .find(|h| h.field.equiv(key))
                .map(|h| h.value.as_str())
        };
        let ok = header("Host") == Some(host.as_str())
            && header("Origin").is_none_or(|s| s == url)
            && !matches!(header("Sec-Fetch-Site"), Some("cross-site" | "same-site"));
        let answer = if ok && req.method() == &Method::Get {
            library.route(req.url())
        } else if ok
            && req.method() == &Method::Post
            && req.url() == "/search"
            && header("Origin") == Some(url.as_str())
            && header("Content-Type") == Some("application/json")
        {
            use std::io::Read;
            let mut data = vec![];
            req.as_reader().take(16385).read_to_end(&mut data)?;
            library.google(&data)
        } else {
            Err(anyhow::anyhow!("forbidden"))
        };
        let (status, body, mime) = match answer {
            Ok((body, mime)) => (200, body, mime),
            Err(_) => (404, vec![], "text/plain"),
        };
        let mut resp = Response::from_data(body).with_status_code(status);
        for (name, value) in [
            ("Content-Type", mime),
            ("Content-Security-Policy", POLICY),
            ("Cache-Control", "no-store"),
            ("X-Content-Type-Options", "nosniff"),
        ] {
            resp.add_header(Header::from_bytes(name, value).unwrap());
        }
        let _ = req.respond(resp);
    }
    Ok(())
}

fn run() -> Result<()> {
    std::thread::spawn(fonts);
    let exe = env::current_exe()?;
    let root = exe
        .ancestors()
        .skip(1)
        .take(3)
        .find(|p| p.join("books").is_dir())
        .map(Path::to_owned)
        .unwrap_or(env::current_dir()?);
    let mut args = env::args().skip(1);
    let mut library = Library::from_dir(&root.join("books"));
    if library.editions.is_empty() {
        library = Library::from_dir(&root.join("format/examples"));
    }
    if args.next().as_deref() == Some("--serve") {
        return serve(
            library,
            args.next().unwrap_or_else(|| "41851".into()).parse()?,
            false,
        );
    }
    #[cfg(windows)]
    return window(library);
    #[cfg(not(windows))]
    serve(library, 41851, true)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error:#}");
        let _ = fs::write("logophage-error.log", format!("{error:#}"));
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn relaunch_recognizes_the_reader_and_rejects_other_services() -> Result<()> {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        let addr = listener.local_addr()?;
        let server = tiny_http::Server::from_listener(listener, None).unwrap();
        let worker = std::thread::spawn(move || {
            for body in ["Other service", "Logophage/0.1"] {
                let req = server
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap();
                assert_eq!(req.url(), "/alive");
                req.respond(tiny_http::Response::from_string(body)).unwrap();
            }
        });
        assert!(!reader_running(addr)?);
        assert!(reader_running(addr)?);
        worker.join().unwrap();
        Ok(())
    }

    #[test]
    fn prior_edition_is_hidden_only_after_replacement_is_present() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let archive = dir.path().join("previous");
        fs::create_dir(&archive)?;
        let old = include_str!("../../format/examples/contents.nou");
        fs::write(dir.path().join("old.nou"), old)?;
        fs::write(archive.join("archived.nou"), old)?;
        assert_eq!(Library::from_dir(dir.path()).editions.len(), 1);
        fs::write(
            dir.path().join("new.nou"),
            old.replace("crossing.en.2", "crossing.en.3"),
        )?;
        let shelf = Library::from_dir(dir.path());
        assert_eq!(shelf.editions.len(), 1);
        let ed = &shelf.editions[0];
        assert_eq!(ed.header["id"], "crossing.en.3");
        assert_eq!(ed.header["history"], json!(["crossing.en.2"]));
        assert!(shelf.route("/inspect/0").is_ok());
        assert!(shelf.current.lock().unwrap().is_none());
        assert!(shelf.route("/book/0").is_ok());
        assert!(shelf.route("/book/0/unknown").is_err());
        Ok(())
    }
}
