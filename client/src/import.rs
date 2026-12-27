//! Browser-selected bytes only. Never let a page choose a source path, an
//! executable or a destination. The converter runs outside the reader.
use anyhow::{Context, Result, bail, ensure};
use nou::Book;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File},
    io::{ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, Weak},
    thread,
    time::{Duration, Instant},
};
use tempfile::{NamedTempFile, TempDir, TempPath};

const CHUNK: usize = 1024 * 1024;
const LIMIT: u64 = 512 * CHUNK as u64;
const STALE: Duration = Duration::from_secs(180);
const NEEDS_OCR: &str = "Install Tesseract or set NOU_TESSERACT to its full executable path.";

fn local_file(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.is_file() && crate::direct_entry(&m))
}

fn tesseract() -> Option<PathBuf> {
    fn valid(path: PathBuf) -> Option<PathBuf> {
        let name = format!("tesseract{}", env::consts::EXE_SUFFIX);
        if !path.is_absolute() || !path.file_name()?.eq_ignore_ascii_case(&name) {
            return None;
        }
        let meta = path.symlink_metadata().ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o111 == 0 {
                return None;
            }
        }
        (crate::direct_entry(&meta) && meta.is_file()).then_some(path)
    }
    if let Some(program) = env::var_os("NOU_TESSERACT") {
        return valid(program.into());
    }
    #[cfg(windows)]
    let mut programs = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(env::var_os)
        .map(|root| PathBuf::from(root).join("Tesseract-OCR/tesseract.exe"));
    #[cfg(not(windows))]
    let mut programs = ["/usr/bin/tesseract", "/usr/local/bin/tesseract"]
        .into_iter()
        .map(PathBuf::from);
    programs.find_map(valid)
}

pub fn ocr_available() -> bool {
    tesseract().is_some()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    name: String,
    size: u64,
    title: Option<String>,
    #[serde(default)]
    authors: Vec<String>,
    lang: Option<String>,
    #[serde(default)]
    ocr: bool,
}

impl Request {
    fn parse(body: &[u8]) -> Result<Self> {
        ensure!(body.len() <= 16_384, "Too much book information.");
        let req: Self = serde_json::from_slice(body).context("Invalid file information.")?;
        ensure!(req.size > 0, "This file is empty.");
        ensure!(req.size <= LIMIT, "Choose a file of at most 512 MiB.");
        let name = req.name.as_str();
        let (stem, ext) = name.rsplit_once('.').context("Missing file extension.")?;
        let ext = ext.to_ascii_lowercase();
        ensure!(
            matches!(
                ext.as_str(),
                "epub" | "pdf" | "fb2" | "txt" | "html" | "htm" | "xhtml" | "nou"
            ),
            "Choose an EPUB, PDF, FB2, text, HTML or Noumenon file."
        );
        // Apply Windows filename rules on Linux too so a shelf stays portable.
        let device = stem.split('.').next().unwrap().trim().to_ascii_uppercase();
        let reserved = matches!(
            device.as_str(),
            "NUL" | "CON" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
        ) || device
            .strip_prefix("COM")
            .or_else(|| device.strip_prefix("LPT"))
            .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n));
        ensure!(
            !reserved
                && !stem.trim_matches(['.', ' ']).is_empty()
                && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
                && !name.chars().any(char::is_control)
                && name.len() <= 228,
            "Rename this file with a shorter, portable filename."
        );
        ensure!(
            ext != "nou" || (req.title.is_none() && req.authors.is_empty() && req.lang.is_none()),
            "An existing edition keeps its original metadata."
        );
        if req.ocr {
            ensure!(ext == "pdf", "OCR is available only for PDFs.");
            ensure!(ocr_available(), NEEDS_OCR);
        }
        for field in req.title.iter().chain(&req.authors).chain(&req.lang) {
            ensure!(
                !field.trim().is_empty() && !field.chars().any(char::is_control),
                "Remove blank values and line breaks from the book information."
            );
        }
        Ok(req)
    }
}

pub(crate) struct Imports {
    books: PathBuf,
    slot: Arc<Mutex<Slot>>,
}

struct Slot {
    id: u64,
    updated: Instant,
    state: State,
}

enum State {
    Idle,
    Receiving(Upload),
    Working(File, thread::JoinHandle<()>),
    Done(Value),
}

struct Upload {
    file: File,
    dir: TempDir,
    request: Request,
    received: u64,
}

fn check_shelf(books: &Path) -> Result<()> {
    let meta = books.symlink_metadata()?;
    ensure!(
        crate::direct_entry(&meta) && meta.is_dir(),
        "Choose a local books folder without links."
    );
    Ok(())
}

impl Upload {
    fn new(books: &Path, request: Request) -> Result<Self> {
        fs::create_dir_all(books).context("Could not create the books folder.")?;
        check_shelf(books)?;
        let mut builder = tempfile::Builder::new();
        builder.prefix(".logophage-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder
            .tempdir_in(books)
            .context("The books folder is not writable.")?;
        let mut options = File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // A direct .nou upload keeps these permissions when published.
            options.mode(0o600);
        }
        let file = options
            .write(true)
            .create_new(true)
            .open(dir.path().join(&request.name))?;
        Ok(Self {
            file,
            dir,
            request,
            received: 0,
        })
    }
}

// Invalidate the ticket and close the progress file before the worker removes
// its directory. The worker needs this same lock to observe cancellation.
fn replace_and_wait(mut slot: MutexGuard<'_, Slot>, next: State) {
    if let State::Working(log, worker) = std::mem::replace(&mut slot.state, next) {
        drop(log);
        drop(slot);
        let _ = worker.join();
    }
}

impl Drop for Imports {
    fn drop(&mut self) {
        let slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        replace_and_wait(slot, State::Idle);
    }
}

impl Imports {
    pub fn new(books: PathBuf) -> Self {
        Self {
            books,
            slot: Arc::new(Mutex::new(Slot {
                id: 0,
                updated: Instant::now(),
                state: State::Idle,
            })),
        }
    }

    pub fn post(&self, path: &str, body: &[u8]) -> Result<Value> {
        let mut slot = self.slot.lock().ok().context("Import unavailable.")?;
        if path == "/import" {
            ensure!(
                matches!(slot.state, State::Idle | State::Done(_))
                    || slot.updated.elapsed() >= STALE,
                "Another import is in progress."
            );
            let upload = Upload::new(&self.books, Request::parse(body)?)?;
            slot.id += 1;
            slot.updated = Instant::now();
            let id = slot.id;
            replace_and_wait(slot, State::Receiving(upload));
            return Ok(json!({"id":id}));
        }

        let (id, action) = path
            .strip_prefix("/import/")
            .and_then(|s| s.split_once('/'))
            .context("Unknown import action.")?;
        ensure!(
            id.parse::<u64>().ok() == Some(slot.id) && !matches!(slot.state, State::Idle),
            "This import is no longer active."
        );
        let id = slot.id;
        slot.updated = Instant::now();
        match (action, &mut slot.state) {
            ("status" | "cancel", State::Done(result)) => {
                Ok(result.clone()) // A late cancel reports what actually happened.
            }
            ("cancel", _) => {
                replace_and_wait(slot, State::Idle);
                Ok(json!({}))
            }
            ("status", State::Working(log, _)) => {
                Ok(progress(log).unwrap_or_else(|| json!({"state":"working"})))
            }
            ("status", _) => bail!("The upload has not finished."),
            ("finish", State::Receiving(pending)) => {
                ensure!(
                    pending.received == pending.request.size,
                    "Upload incomplete. Select the file again."
                );
                // Separate cursors keep a status poll from moving the converter's
                // stderr position. Unlink the temporary log as soon as both open.
                let log = NamedTempFile::new_in(pending.dir.path())?;
                let monitor = log.reopen()?;
                let stderr = log.into_file();
                let State::Receiving(upload) = std::mem::replace(&mut slot.state, State::Idle)
                else {
                    unreachable!()
                };
                let weak = Arc::downgrade(&self.slot);
                let books = self.books.clone();
                let worker = thread::Builder::new()
                    .name("import".into())
                    .spawn(move || finish(upload, &books, weak, id, stderr))
                    .context("Could not start the importer.")?;
                slot.state = State::Working(monitor, worker);
                Ok(json!({}))
            }
            (offset, State::Receiving(upload)) => {
                ensure!(
                    offset.parse::<u64>().ok() == Some(upload.received),
                    "Unexpected file offset."
                );
                let end = upload.received + body.len() as u64;
                ensure!(
                    (1..=CHUNK).contains(&body.len()) && end <= upload.request.size,
                    "Invalid upload chunk."
                );
                if let Err(error) = upload.file.write_all(body) {
                    slot.state = State::Idle;
                    return Err(error).context("Could not save the upload. Check free space.");
                }
                upload.received = end;
                Ok(json!({"received":end}))
            }
            _ => bail!("Upload already closed."),
        }
    }
}

fn finish(upload: Upload, books: &Path, weak: Weak<Mutex<Slot>>, id: u64, stderr: File) {
    drop(upload.file);
    let active = |slot: &Slot| slot.id == id && matches!(slot.state, State::Working(..));
    let running = || {
        weak.upgrade()
            .is_some_and(|s| s.lock().is_ok_and(|slot| active(&slot)))
    };
    if !running() {
        return;
    }
    let request = upload.request;
    let source = upload.dir.path().join(&request.name);
    let converted = !request.name.to_ascii_lowercase().ends_with(".nou");
    let edition = if converted {
        upload.dir.path().join("edition.nou")
    } else {
        source.clone()
    };
    let prepared = (|| -> Result<_> {
        let cmd = converter(&request, &source, &edition)?;
        let summary = convert(cmd, running, stderr)?;
        let header = Book::header(&edition)?;
        ensure!(
            header["id"] == summary["edition"],
            "The converter returned an unexpected edition."
        );
        let duplicate = duplicate(books, &edition, &header["id"], running)?;
        Ok((summary, header, duplicate))
    })();

    // Conversion and large comparisons run unlocked. Only commit the complete
    // files while holding the same lock as cancel, after checking the ticket.
    let Some(shared) = weak.upgrade() else { return };
    let Ok(mut slot) = shared.lock() else { return };
    if !active(&slot) {
        return;
    }
    let result = prepared.and_then(|(summary, header, duplicate)| {
        if !duplicate {
            let stem = request.name.rsplit_once('.').unwrap().0;
            publish(books, stem, &edition, converted)?;
        }
        Ok(json!({
            "state":if duplicate { "duplicate" } else { "added" },
            "edition":header["id"],"title":header["title"],"issues":summary["issues"].as_u64().unwrap_or(0)
        }))
    });
    slot.state = State::Done(
        result.unwrap_or_else(|err| json!({"state":"error","message":err.to_string()})),
    );
    drop(upload.dir);
}

fn converter(request: &Request, source: &Path, edition: &Path) -> Result<Command> {
    let bin = env::current_exe()?.with_file_name(if cfg!(windows) { "nou.exe" } else { "nou" });
    ensure!(
        local_file(&bin),
        "The converter is missing. Close Logophage and run the launcher with --rebuild."
    );
    let mut cmd = Command::new(&bin);
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    if source == edition {
        cmd.arg("check").arg(source);
    } else {
        cmd.arg("convert").arg(source).arg("-o").arg(edition);
        cmd.env("NOU_READER_PIPE", "1");
        cmd.args(request.title.iter().map(|s| format!("--title={s}")));
        cmd.args(request.authors.iter().map(|s| format!("--author={s}")));
        cmd.args(request.lang.iter().map(|s| format!("--lang={s}")));
        if request.ocr {
            cmd.arg("--ocr").arg(tesseract().context(NEEDS_OCR)?);
            cmd.stdin(Stdio::piped());
        }
    }
    Ok(cmd)
}

fn tail(file: &mut File, limit: u64) -> Result<String> {
    let start = file.metadata()?.len().saturating_sub(limit);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn progress(log: &mut File) -> Option<Value> {
    let text = tail(log, 128).ok()?;
    let complete = &text[..text.rfind('\n')?];
    let mut fields = complete
        .lines()
        .next_back()?
        .strip_prefix("@nou ")?
        .split_whitespace();
    let phase = fields.next()?;
    let page = fields.next()?.parse::<u32>().ok()?;
    let total = fields.next()?.parse::<u32>().ok()?;
    (matches!(phase, "text" | "scan" | "check") && (1..=total).contains(&page))
        .then(|| json!({"state":"working","phase":phase,"page":page,"total":total}))
}

fn convert(mut cmd: Command, running: impl Fn() -> bool, mut err: File) -> Result<Value> {
    // Spool the two streams instead of waiting on a pipe with a full buffer.
    let mut out = tempfile::tempfile()?;
    let mut child = cmd
        .stdout(out.try_clone()?)
        .stderr(err.try_clone()?)
        .spawn()
        .context("Could not run the converter.")?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if running() && start.elapsed() < Duration::from_secs(3600) => {
                thread::sleep(Duration::from_millis(50))
            }
            _ => {
                // Let an OCR conversion stop and reap its current Tesseract
                // process before resorting to killing an unresponsive converter.
                if child.stdin.take().is_some() {
                    for _ in 0..20 {
                        thread::sleep(Duration::from_millis(50));
                        if matches!(child.try_wait(), Ok(Some(_))) {
                            break;
                        }
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
                bail!("The conversion stopped or took too long.");
            }
        }
    };
    if !status.success() {
        let text = tail(&mut err, 4096)?;
        let reason = text
            .lines()
            .find_map(|s| s.strip_prefix("Error: "))
            .unwrap_or("Could not read this file.");
        if reason.contains("loading PDFium") {
            bail!("PDF import needs PDFium. Install it beside the converter or set NOU_PDFIUM.");
        }
        if reason.contains("UTF-8") {
            bail!("Save the text as UTF-8 or UTF-16 with a byte order mark.");
        }
        if text.contains("Tesseract timed out") {
            bail!("OCR timed out after two minutes {reason}. Try again without OCR.");
        }
        if text.contains("Tesseract") {
            bail!("Check the Tesseract installation and installed OCR language data.");
        }
        if reason.contains(['/', '\\']) {
            bail!("The converter could not read this file. Check the source and try again.");
        }
        bail!("{}", reason.chars().take(240).collect::<String>());
    }
    out.rewind()?;
    serde_json::from_reader(out.take(64 * 1024)).context("Could not read the converter result.")
}

fn identical(left: &Path, right: &Path, running: &impl Fn() -> bool) -> Result<bool> {
    let mut a = File::open(left)?;
    let mut b = File::open(right)?;
    let mut remaining = a.metadata()?.len();
    if remaining != b.metadata()?.len() {
        return Ok(false);
    }
    let mut x = vec![0; 64 * 1024];
    let mut y = vec![0; x.len()];
    while remaining > 0 {
        ensure!(running(), "Import cancelled.");
        let n = remaining.min(x.len() as u64) as usize;
        a.read_exact(&mut x[..n])?;
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        remaining -= n as u64;
    }
    Ok(true)
}

fn duplicate(books: &Path, edition: &Path, id: &Value, running: impl Fn() -> bool) -> Result<bool> {
    check_shelf(books)?;
    let mut found = false;
    for entry in fs::read_dir(books)? {
        ensure!(running(), "Import cancelled.");
        let path = entry?.path();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("nou"))
        {
            continue;
        }
        if local_file(&path) && Book::header(&path).is_ok_and(|h| h["id"] == *id) {
            ensure!(
                identical(&path, edition, &running)?,
                "A different book already uses this edition ID. Give the changed edition a new ID."
            );
            found = true;
        }
    }
    Ok(found)
}

fn available(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
    }
}

fn publish(books: &Path, stem: &str, edition: &Path, converted: bool) -> Result<()> {
    check_shelf(books)?;
    let report = edition.with_extension("nou.review.json");
    ensure!(
        local_file(edition) && (!converted || local_file(&report)),
        "Missing or linked converter output."
    );
    for n in 1..=10_000 {
        let name = if n == 1 {
            format!("{stem}.nou")
        } else {
            format!("{stem} ({n}).nou")
        };
        let to = books.join(name);
        let sidecar = to.with_extension("nou.review.json");
        if !available(&to)?
            || !available(&sidecar)?
            || !available(&to.with_extension("nou.notes.jsonl"))?
            || !available(&to.with_extension("nou.notes.lock"))?
        {
            continue;
        }
        // The reader discovers .nou files only. Make the review visible first,
        // then atomically expose the validated edition without overwriting.
        if converted {
            TempPath::try_from_path(&report)?
                .persist_noclobber(&sidecar)
                .context("Could not save the review report.")?;
        }
        if let Err(err) = TempPath::try_from_path(edition)?.persist_noclobber(&to) {
            if converted {
                let _ = fs::remove_file(sidecar);
            }
            return Err(err).context("Could not add the edition. Try importing it again.");
        }
        return Ok(());
    }
    bail!("Too many books with this filename. Rename the source and try again.")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../format/examples/contents.nou");

    #[test]
    fn metadata_cannot_name_paths_devices_or_commands() {
        let parse = |v: Value| Request::parse(v.to_string().as_bytes());
        for name in [
            "../a.txt",
            r"..\a.nou",
            "/a.nou",
            "X:Book.epub",
            "a:x.txt",
            "a\0.txt",
            "no extension",
            "clock.bat",
            ".txt",
            ".. .txt",
            "PRN.pdf",
            "com1.doc.txt",
            "LpT².nou",
        ] {
            assert!(parse(json!({"name":name,"size":1})).is_err(), "{name}");
        }
        for request in [
            json!({"name":"a.pdf","size":0}),
            json!({"name":"a.pdf","size":LIMIT+1}),
            json!({"name":"a.pdf","size":1,"ocr":"program"}),
            json!({"name":"a.pdf","size":1,"output":"elsewhere"}),
            json!({"name":"a.txt","size":1,"ocr":true}),
            json!({"name":"a.nou","size":1,"title":"Changed"}),
            json!({"name":"a.txt","size":1,"authors":[""]}),
        ] {
            assert!(parse(request).is_err());
        }
        assert!(parse(json!({"name":"月 & Rain.PdF","size":LIMIT,"title":"--title"})).is_ok());
        assert!(parse(json!({"name":"Book.FB2","size":1})).is_ok());
        assert!(parse(json!({"name":"Book.EPUB","size":1,"authors":["α","β"]})).is_ok());
    }

    #[test]
    fn chunks_are_ordered_and_bounded_and_cancel_removes_staging() -> Result<()> {
        let root = tempfile::tempdir()?;
        let imports = Imports::new(root.path().to_owned());
        let start = br#"{"name":"a.txt","size":4}"#;
        assert_eq!(imports.post("/import", start)?["id"], 1);
        assert!(imports.post("/import", start).is_err());
        assert!(imports.post("/import/1/0", b"").is_err());
        assert!(imports.post("/import/1/1", b"bad").is_err());
        assert_eq!(imports.post("/import/1/0", b"ab")?["received"], 2);
        assert!(imports.post("/import/1/0", b"ab").is_err());
        assert!(imports.post("/import/1/finish", b"{}").is_err());
        assert!(imports.post("/import/1/2", b"cde").is_err());
        assert_eq!(imports.post("/import/1/2", b"cd")?["received"], 4);
        imports.post("/import/1/cancel", b"{}")?;
        assert_eq!(fs::read_dir(root.path())?.count(), 0);
        assert_eq!(
            imports.post("/import", br#"{"name":"b.pdf","size":2000000}"#)?["id"],
            2
        );
        assert!(imports.post("/import/1/cancel", b"{}").is_err());
        assert!(imports.post("/import/2/0", &vec![0; CHUNK + 1]).is_err());
        assert_eq!(imports.post("/import/2/0", b"ok")?["received"], 2);
        drop(imports);
        assert_eq!(fs::read_dir(root.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn closing_during_worker_startup_removes_the_source_and_log() -> Result<()> {
        let root = tempfile::tempdir()?;
        let imports = Imports::new(root.path().to_owned());
        imports.post("/import", br#"{"name":"broken.nou","size":1}"#)?;
        imports.post("/import/1/0", b"!")?;
        imports.post("/import/1/finish", b"{}")?;
        drop(imports);
        assert_eq!(fs::read_dir(root.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn cancel_and_shutdown_reap_the_converter() -> Result<()> {
        // Run this test in a child process as a deliberately slow converter.
        // Its working directory cannot be removed on Windows until it exits.
        const CHILD: &str = "LOGOPHAGE_TEST_SLOW_CONVERTER";
        if env::var_os(CHILD).is_some() {
            let _ready = File::create_new("ready")?;
            thread::sleep(Duration::from_secs(10));
            return Ok(());
        }
        for cancel in [true, false] {
            let root = tempfile::tempdir()?;
            let imports = Imports::new(root.path().to_owned());
            let stage = tempfile::tempdir_in(root.path())?;
            let ready = stage.path().join("ready");
            let mut cmd = Command::new(env::current_exe()?);
            cmd.arg("cancel_and_shutdown_reap_the_converter")
                .current_dir(stage.path())
                .env(CHILD, "1");
            let (tx, done) = std::sync::mpsc::channel();
            let job = Arc::clone(&imports.slot);
            let mut slot = imports.slot.lock().unwrap();
            slot.id = 1;
            let monitor = tempfile::tempfile()?;
            let stderr = tempfile::tempfile()?;
            let worker = thread::spawn(move || {
                let running = || matches!(job.lock().unwrap().state, State::Working(..));
                let result = convert(cmd, running, stderr);
                drop(stage);
                tx.send(result).unwrap();
            });
            slot.state = State::Working(monitor, worker);
            drop(slot);
            let start = Instant::now();
            while !ready.is_file() {
                ensure!(
                    start.elapsed() < Duration::from_secs(5),
                    "Child did not start."
                );
                thread::sleep(Duration::from_millis(10));
            }
            if cancel {
                imports.post("/import/1/cancel", b"{}")?;
            } else {
                drop(imports);
            }
            assert!(done.try_recv()?.is_err());
            assert!(start.elapsed() < Duration::from_secs(8));
            assert_eq!(fs::read_dir(root.path())?.count(), 0);
        }
        Ok(())
    }

    #[test]
    fn progress_is_bounded_and_does_not_move_the_writers_cursor() -> Result<()> {
        let log = NamedTempFile::new()?;
        let mut monitor = log.reopen()?;
        let mut output = log.into_file();
        assert!(progress(&mut monitor).is_none());
        output.write_all(&[b' '; 512])?;
        output.write_all(b"\n@nou text 12 80\n@nou scan 2")?;
        let position = output.stream_position()?;
        assert_eq!(
            progress(&mut monitor),
            Some(json!({
                "state":"working", "phase":"text", "page":12, "total":80
            }))
        );
        assert_eq!(output.stream_position()?, position);
        output.write_all(b" 80\n")?;
        assert_eq!(progress(&mut monitor).unwrap()["phase"], "scan");
        output.write_all(b"@nou scan 81 80\n")?;
        assert!(progress(&mut monitor).is_none());
        output.write_all(b"@nou private 1 10\n")?;
        assert!(progress(&mut monitor).is_none());
        Ok(())
    }

    #[test]
    fn failed_job_never_publishes_and_allows_retry() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let imports = Imports::new(dir.path().to_owned());
        let start = br#"{"name":"broken.nou","size":1}"#;
        imports.post("/import", start)?;
        imports.post("/import/1/0", b"!")?;
        imports.post("/import/1/finish", b"{}")?;
        assert!(imports.post("/import/1/finish", b"{}").is_err());
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = imports.post("/import/1/status", b"{}")?;
            if status["state"] != "working" {
                assert_eq!(status["state"], "error");
                assert!(!status["message"].as_str().unwrap().is_empty());
                assert_eq!(imports.post("/import/1/cancel", b"{}")?, status);
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!dir.path().join("broken.nou").exists());
        assert_eq!(imports.post("/import", start)?["id"], 2);
        Ok(())
    }

    #[test]
    fn publication_preserves_existing_files_and_distinguishes_id_conflicts() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let books = dir.path();
        let stage = tempfile::tempdir_in(books)?;
        let path = stage.path().join("edition.nou");
        fs::write(&path, SAMPLE)?;
        let id = &Book::header(&path)?["id"];
        assert!(!duplicate(books, &path, id, || true)?);
        assert!(publish(books, "New", &path, true).is_err());
        assert!(!books.join("New.nou").exists());
        fs::write(books.join("New.nou"), "first")?;
        fs::write(books.join("New (2).nou.review.json"), "second")?;
        fs::write(books.join("New (3).nou.notes.jsonl"), "private")?;
        fs::write(path.with_extension("nou.review.json"), "{}")?;
        publish(books, "New", &path, true)?;
        assert_eq!(fs::read_to_string(books.join("New.nou"))?, "first");
        assert_eq!(
            fs::read_to_string(books.join("New (2).nou.review.json"))?,
            "second"
        );
        assert_eq!(
            fs::read_to_string(books.join("New (4).nou.review.json"))?,
            "{}"
        );
        assert_eq!(
            fs::read_to_string(books.join("New (3).nou.notes.jsonl"))?,
            "private"
        );
        assert_eq!(fs::read_to_string(books.join("New (4).nou"))?, SAMPLE);
        fs::write(&path, SAMPLE)?;
        assert!(duplicate(books, &path, id, || true)?);
        assert!(duplicate(books, &path, id, || false).is_err());
        assert!(identical(&path, &path, &|| false).is_err());
        fs::write(&path, SAMPLE.replace("Crossing", "New Book"))?;
        assert!(duplicate(books, &path, id, || true).is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn links_are_neither_read_as_editions_nor_overwritten() -> Result<()> {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir()?;
        let books = root.path().join("books");
        fs::create_dir(&books)?;
        let link = root.path().join("link");
        symlink(&books, &link)?;
        assert!(
            Imports::new(link)
                .post("/import", br#"{"name":"a.pdf","size":1}"#)
                .is_err()
        );
        let source = root.path().join("source.nou");
        fs::write(&source, SAMPLE)?;
        symlink(&source, books.join("Story.nou"))?;
        let id = &Book::header(&source)?["id"];
        assert!(!duplicate(&books, &source, id, || true)?);
        publish(&books, "Story", &source, false)?;
        assert!(books.join("Story.nou").is_symlink());
        assert_eq!(fs::read_to_string(books.join("Story (2).nou"))?, SAMPLE);
        Ok(())
    }
}
