//! Shared local protocol for the native WebView and loopback browser.
use crate::{import::Imports, library::Library, passages::Searches, search};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{path::PathBuf, sync::OnceLock};

pub const APPLICATION: &str = concat!("Logophage/", env!("CARGO_PKG_VERSION"));

pub const POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";
pub fn fonts() -> &'static [u8] {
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

pub const JSON: &str = "application/json";
pub const BINARY: &str = "application/octet-stream";
const CHUNK_LIMIT: usize = 1024 * 1024;
const JSON_LIMIT: usize = 16384;
pub fn request_limit(path: &str) -> (&'static str, usize) {
    if path.starts_with("/notes/@") || matches!(path, "/passages" | "/locate") {
        (JSON, 4 * 1024 * 1024)
    } else if path.starts_with("/import/")
        && path
            .rsplit('/')
            .next()
            .is_some_and(|n| n.parse::<u64>().is_ok())
    {
        (BINARY, CHUNK_LIMIT)
    } else {
        (JSON, JSON_LIMIT)
    }
}
type Body = (Vec<u8>, &'static str);
pub struct Reply(pub u16, pub Vec<u8>, pub &'static str);
pub struct Reader {
    books: PathBuf,
    library: Library,
    imports: Imports,
    searches: Searches,
}
impl Reader {
    pub fn new(books: PathBuf) -> Self {
        Self {
            imports: Imports::new(books.clone()),
            books,
            library: Library::default(),
            searches: Searches::default(),
        }
    }
    // A loopback relaunch must identify the same library without sending the
    // user's directory name. The books folder may not exist until first import.
    pub fn instance(&self) -> String {
        let path = self
            .books
            .canonicalize()
            .unwrap_or_else(|_| self.books.clone());
        let id = Sha256::digest(path.as_os_str().as_encoded_bytes());
        format!("{APPLICATION} {id:x}")
    }
    pub fn get(&mut self, path: &str) -> Reply {
        match self.read(path) {
            Ok((body, mime)) => Reply(200, body, mime),
            Err(_) => Reply(404, Vec::new(), "text/plain"),
        }
    }
    pub fn post(&mut self, path: &str, mime: &str, body: &[u8]) -> Reply {
        match self.write(path, mime, body) {
            Ok(value) => Reply(200, value.to_string().into_bytes(), JSON),
            Err(error) => Reply(
                400,
                json!({"message":error.to_string()})
                    .to_string()
                    .into_bytes(),
                JSON,
            ),
        }
    }
    fn write(&mut self, path: &str, mime: &str, body: &[u8]) -> Result<Value> {
        let (expected, limit) = request_limit(path);
        ensure!(
            mime == expected && body.len() <= limit,
            "Invalid request type or size."
        );
        if path == "/locate" {
            return self.library.locate(body);
        }
        if path == "/search" {
            let data: Value = serde_json::from_slice(body)?;
            search::search(
                data["browser"].as_str().context("missing browser")?,
                data["text"].as_str().context("missing selection")?,
            )?;
            return Ok(json!({}));
        }
        if path == "/import" || path.starts_with("/import/") {
            return self.imports.post(path, body);
        }
        if path == "/passages" || path.starts_with("/passages/") {
            return self.searches.post(&self.library, path, body);
        }
        if let Some(key) = path
            .strip_prefix("/notes/")
            .filter(|key| key.starts_with('@'))
        {
            return self.library.save_notes(key, body);
        }
        bail!("Unknown request.")
    }
    fn read(&mut self, path: &str) -> Result<Body> {
        const SCRIPT: &str = "text/javascript; charset=utf-8";
        const STYLE: &str = "text/css; charset=utf-8";
        let answer = match path {
            "/" => (
                include_bytes!("../index.html").to_vec(),
                "text/html; charset=utf-8",
            ),
            "/shell.js" => (include_bytes!("../shell.js").to_vec(), SCRIPT),
            "/reader.js" => (include_bytes!("../reader.js").to_vec(), SCRIPT),
            "/bookmarks.js" => (include_bytes!("../bookmarks.js").to_vec(), SCRIPT),
            "/position.js" => (include_bytes!("../position.js").to_vec(), SCRIPT),
            "/skim.js" => (include_bytes!("../skim.js").to_vec(), SCRIPT),
            "/pagination.js" => (include_bytes!("../pagination.js").to_vec(), SCRIPT),
            "/pagination.css" => (include_bytes!("../pagination.css").to_vec(), STYLE),
            "/find.js" => (include_bytes!("../find.js").to_vec(), SCRIPT),
            "/library.js" => (include_bytes!("../library.js").to_vec(), SCRIPT),
            "/inspect.js" => (include_bytes!("../inspect.js").to_vec(), SCRIPT),
            "/shelf.js" => (include_bytes!("../shelf.js").to_vec(), SCRIPT),
            "/shelf.css" => (include_bytes!("../shelf.css").to_vec(), STYLE),
            "/passages.js" => (include_bytes!("../passages.js").to_vec(), SCRIPT),
            "/listen.css" => (include_bytes!("../listen.css").to_vec(), STYLE),
            "/listen.js" => (include_bytes!("../listen.js").to_vec(), SCRIPT),
            "/reading.css" => (include_bytes!("../reading.css").to_vec(), STYLE),
            "/settings.css" => (include_bytes!("../settings.css").to_vec(), STYLE),
            "/notes.js" => (include_bytes!("../notes.js").to_vec(), SCRIPT),
            "/notes.css" => (include_bytes!("../notes.css").to_vec(), STYLE),
            "/import.js" => (include_bytes!("../import.js").to_vec(), SCRIPT),
            "/style.css" => (include_bytes!("../style.css").to_vec(), STYLE),
            "/library.css" => (include_bytes!("../library.css").to_vec(), STYLE),
            "/capabilities" => (
                json!({"ocr":crate::import::ocr_available()})
                    .to_string()
                    .into_bytes(),
                JSON,
            ),
            "/range.svg" => (include_bytes!("../range.svg").to_vec(), "image/svg+xml"),
            "/fonts/Literata.woff2" => (
                include_bytes!("../fonts/Literata.woff2").to_vec(),
                "font/woff2",
            ),
            "/fonts/Literata-Italic.woff2" => (
                include_bytes!("../fonts/Literata-Italic.woff2").to_vec(),
                "font/woff2",
            ),
            "/fonts/licenses" => (
                concat!(
                    include_str!("../fonts/Geist-OFL.txt"),
                    "\n\n",
                    include_str!("../fonts/Literata-OFL.txt")
                )
                .as_bytes()
                .to_vec(),
                "text/plain; charset=utf-8",
            ),
            "/fonts/Geist.woff2" => (
                include_bytes!("../fonts/Geist.woff2").to_vec(),
                "font/woff2",
            ),
            "/mark.svg" => (include_bytes!("../mark.svg").to_vec(), "image/svg+xml"),
            "/alive" => (APPLICATION.as_bytes().to_vec(), "text/plain"),
            "/instance" => (self.instance().into_bytes(), "text/plain"),
            "/fonts" => (fonts().to_vec(), "application/json"),
            "/browsers" => (serde_json::to_vec(&search::browsers())?, "application/json"),
            "/library" => {
                self.library = Library::from_dir(&self.books);
                return self.library.route(path);
            }
            _ => return self.library.route(path),
        };
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_wrong_formats_and_oversized_messages() {
        let temp = tempfile::tempdir().unwrap();
        let mut reader = Reader::new(temp.path().to_owned());
        for (path, mime, bytes) in [
            ("/import", "text/plain", 5),
            ("/import", BINARY, 12),
            ("/import/1/0", JSON, 2),
            ("/import/1/0", BINARY, CHUNK_LIMIT + 1),
            ("/import/1/status", BINARY, 2),
            ("/notes/@edition", BINARY, 2),
            ("/passages", BINARY, 2),
            ("/locate", BINARY, 2),
            ("/passages/1", JSON, JSON_LIMIT + 1),
            ("/search", JSON, JSON_LIMIT + 1),
        ] {
            let reply = reader.post(path, mime, &vec![0; bytes]);
            assert_eq!(reply.0, 400);
            assert!(String::from_utf8(reply.1).unwrap().contains("type or size"));
        }
    }
}
