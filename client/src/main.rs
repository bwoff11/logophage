#![cfg_attr(windows, windows_subsystem = "windows")]
mod catalog;
mod import;
mod library;
mod notes;
mod passages;
mod protocol;
mod search;
#[cfg(windows)]
mod window;

use anyhow::Result;
use protocol::{POLICY, Reader, Reply, request_limit};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::Duration,
};

// Reject links and Windows reparse points before treating shelf entries as
// private files or directories. Callers separately check the required type.
fn direct_entry(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}

#[cfg(windows)]
fn desktop(mut reader: Reader) -> Result<()> {
    use anyhow::Context;
    use std::sync::mpsc;
    use tao::{
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoop},
        platform::windows::WindowBuilderExtWindows,
        window::WindowBuilder,
    };
    let events = EventLoop::new();
    let dir = PathBuf::from(env::var_os("LOCALAPPDATA").context("Missing LOCALAPPDATA")?)
        .join("Logophage/WebView");
    let preferences = dir.with_file_name("window.json");
    let mut placement = window::Placement::load(&preferences);
    let screen = events
        .primary_monitor()
        .map(|monitor| monitor.size().to_logical(monitor.scale_factor()));
    let (size, minimum) = placement.sizes(screen);
    let window = WindowBuilder::new()
        .with_title("Logophage")
        .with_window_icon(window::icon(32))
        .with_taskbar_icon(window::icon(64))
        .with_inner_size(size)
        .with_min_inner_size(minimum)
        .with_maximized(placement.maximized)
        .build(&events)?;
    let mut context = wry::WebContext::new(Some(dir));
    // Keep parsing, disk access and image decoding off the native event loop.
    let (sender, requests) =
        mpsc::channel::<Option<(wry::http::Request<Vec<u8>>, wry::RequestAsyncResponder)>>();
    let shutdown = sender.clone();
    let mut worker = Some(std::thread::spawn(move || {
        while let Ok(Some((req, responder))) = requests.recv() {
            let header = |key: &str| req.headers().get(key).and_then(|v| v.to_str().ok());
            let path = req.uri().path();
            let Reply(status, body, mime) = match req.method().as_str() {
                "GET" => reader.get(path),
                "POST"
                    if header("Origin").is_none_or(|s| {
                        matches!(s, "nou://localhost" | "http://nou.localhost")
                    }) =>
                {
                    reader.post(path, header("Content-Type").unwrap_or_default(), req.body())
                }
                _ => Reply(403, Vec::new(), "text/plain"),
            };
            responder.respond(
                wry::http::Response::builder()
                    .status(status)
                    .header("Content-Type", mime)
                    .header("Content-Security-Policy", POLICY)
                    .header("X-Content-Type-Options", "nosniff")
                    .header("Cache-Control", "no-store")
                    .body(body)
                    .unwrap(),
            );
        }
    }));
    let view = wry::WebViewBuilder::new_with_web_context(&mut context)
        .with_asynchronous_custom_protocol("nou".into(), move |_, req, responder| {
            let _ = sender.send(Some((req, responder)));
        })
        .with_navigation_handler(|url| {
            url.starts_with("nou://localhost/") || url.starts_with("http://nou.localhost/")
        })
        .with_url("nou://localhost/")
        .build(&window)?;
    events.run(move |event, _, flow| {
        let _ = (&view, &window, &context);
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } if !window.is_minimized() => {
                placement.record(
                    size.to_logical(window.scale_factor()),
                    window.is_maximized(),
                );
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                window.set_visible(false);
                *flow = ControlFlow::Exit;
            }
            // Tao exits the process after this event, including on Windows
            // sign-out. Drain pending writes and let Reader stop its importer.
            Event::LoopDestroyed => {
                let _ = shutdown.send(None);
                if let Some(worker) = worker.take() {
                    let _ = worker.join();
                }
                let _ = placement.save(&preferences);
            }
            _ => {}
        }
    });
}

// A browser tab can close while its local reader is still waiting for requests.
// Only reuse the server for this library, even when other copies are installed.
fn reader_running(addr: std::net::SocketAddr, instance: &str) -> std::io::Result<bool> {
    use std::io::{Read, Write};
    let timeout = Duration::from_secs(2);
    let mut stream = std::net::TcpStream::connect_timeout(&addr, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    write!(
        stream,
        "GET /instance HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )?;
    let mut reply = String::new();
    stream.take(4096).read_to_string(&mut reply)?;
    Ok(reply
        .split_once("\r\n\r\n")
        .is_some_and(|(head, body)| head.starts_with("HTTP/1.1 200 ") && body == instance))
}

fn serve(mut reader: Reader, port: u16, open: bool) -> Result<()> {
    use tiny_http::{Header, Method, Response, Server};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let listener = match std::net::TcpListener::bind(addr) {
        Ok(listener) => listener,
        Err(e) if open && e.kind() == std::io::ErrorKind::AddrInUse => {
            if !reader_running(addr, &reader.instance()).unwrap_or(false) {
                anyhow::bail!(
                    "Port {port} is busy and this library could not be verified. \
                     Stop the other reader or run ./logophage --serve 41852 and open the printed URL."
                );
            }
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
        let Reply(status, body, mime) = if ok && req.method() == &Method::Get {
            reader.get(req.url())
        } else if ok && req.method() == &Method::Post && header("Origin") == Some(url.as_str()) {
            use std::io::Read;
            let mime = header("Content-Type").unwrap_or_default().to_owned();
            let (_, limit) = request_limit(req.url());
            let mut data = vec![];
            if req
                .as_reader()
                .take((limit + 1) as u64)
                .read_to_end(&mut data)
                .is_err()
            {
                continue;
            }
            reader.post(req.url(), &mime, &data)
        } else {
            Reply(403, vec![], "text/plain")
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

// Unpacked releases carry their own books/ directory. Only the source
// launchers put binaries below it in bin/ or target/{debug,release}/.
fn portable_books(executable: &Path) -> Option<PathBuf> {
    let dir = executable.parent()?;
    let adjacent = dir.join("books");
    if adjacent.is_dir() {
        return Some(adjacent);
    }
    let root = if dir.ends_with("bin") {
        dir.parent()?
    } else if dir.parent()?.ends_with("target") {
        dir.parent()?.parent()?
    } else {
        return None;
    };
    let books = root.join("books");
    books.is_dir().then_some(books)
}

#[cfg(windows)]
fn installed_books() -> Result<PathBuf> {
    use anyhow::Context;
    let data = env::var_os("LOCALAPPDATA").context("Missing LOCALAPPDATA")?;
    Ok(PathBuf::from(data).join("Logophage/books"))
}

#[cfg(not(windows))]
fn installed_books() -> Result<PathBuf> {
    use anyhow::Context;
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/share"))
        })
        .context("Set HOME or XDG_DATA_HOME to an absolute directory")?;
    Ok(data.join("logophage/books"))
}

fn run() -> Result<()> {
    let mut args = env::args().skip(1);
    let command = args.next();
    if matches!(command.as_deref(), Some("--version" | "-V")) {
        println!("Logophage {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    std::thread::spawn(protocol::fonts);
    let books = match portable_books(&env::current_exe()?) {
        Some(path) => path,
        None => installed_books()?,
    };
    let reader = Reader::new(books);
    if command.as_deref() == Some("--serve") {
        return serve(
            reader,
            args.next().unwrap_or_else(|| "41851".into()).parse()?,
            false,
        );
    }
    #[cfg(windows)]
    return desktop(reader);
    #[cfg(not(windows))]
    serve(reader, 41851, true)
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

    #[test]
    fn portable_and_source_layouts_use_their_own_books() -> Result<()> {
        let root = tempfile::tempdir()?;
        let shelf = root.path().join("books");
        fs::create_dir(&shelf)?;
        for binary in ["logophage", "bin/logophage", "target/release/logophage"] {
            assert_eq!(
                portable_books(&root.path().join(binary)),
                Some(shelf.clone())
            );
        }
        let installed = root.path().join("lib/logophage/logophage");
        assert_eq!(portable_books(&installed), None);
        Ok(())
    }

    #[test]
    fn live_reader_reports_the_package_version() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut reader = Reader::new(dir.path().to_owned());
        let name = format!("Logophage/{}", env!("CARGO_PKG_VERSION"));
        assert_eq!(reader.get("/alive").1, name.as_bytes());
        assert!(reader.instance().starts_with(&format!("{name} ")));
        Ok(())
    }

    #[test]
    fn relaunch_reuses_only_the_same_library() -> Result<()> {
        let first = tempfile::tempdir()?;
        let other = tempfile::tempdir()?;
        let mut reader = Reader::new(first.path().to_owned());
        let same = Reader::new(first.path().join(".")).instance();
        let different = Reader::new(other.path().to_owned()).instance();
        assert!(!same.contains(first.path().to_str().unwrap()));
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        let addr = listener.local_addr()?;
        let server = tiny_http::Server::from_listener(listener, None).unwrap();
        let worker = std::thread::spawn(move || {
            for body in [
                b"Other service".to_vec(),
                reader.get("/alive").1,
                reader.get("/instance").1,
                reader.get("/instance").1,
            ] {
                let req = server
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap();
                assert_eq!(req.url(), "/instance");
                req.respond(tiny_http::Response::from_data(body)).unwrap();
            }
        });
        assert!(!reader_running(addr, &same)?);
        assert!(!reader_running(addr, &same)?);
        assert!(!reader_running(addr, &different)?);
        assert!(reader_running(addr, &same)?);
        worker.join().unwrap();
        Ok(())
    }
}
