//! Opt-in, local PDF OCR. Cache coordinates are in points from the top left.
use anyhow::{Context, Result, bail, ensure};
use pdfium_render::prelude::PdfPage;
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    env, fs,
    io::{Read, Seek},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Deserialize)]
pub struct Line {
    pub text: String,
    #[serde(rename = "box")]
    pub bounds: [f32; 4],
    #[serde(default)]
    pub first: bool,
}

impl Line {
    pub fn height(&self) -> f32 {
        self.bounds[3] - self.bounds[1]
    }
}

#[derive(Deserialize)]
pub struct Recognition {
    page: usize,
    pub confidence: f32,
    pub lines: Vec<Line>,
}

#[derive(Deserialize)]
struct Manifest {
    source: String,
    pages: usize,
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let input = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(input.trim_start_matches('\u{feff}'))
        .with_context(|| format!("invalid JSON in {}", path.display()))
}

pub enum Engine {
    Cache(PathBuf),
    Tesseract {
        program: PathBuf,
        lang: String,
        cancelled: Arc<AtomicBool>,
    },
}

impl Engine {
    pub fn open(path: &Path, digest: &str, pages: usize) -> Result<Self> {
        if path.is_dir() {
            let meta: Manifest = read_json(&path.join("source.json"))?;
            ensure!(meta.source == digest, "OCR cache belongs to another PDF");
            ensure!(
                meta.pages == pages,
                "OCR cache page count does not match PDF"
            );
            return Ok(Self::Cache(path.to_owned()));
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        ensure!(
            name.eq_ignore_ascii_case("tesseract") || name.eq_ignore_ascii_case("tesseract.exe"),
            "expected a source-matched OCR directory or the Tesseract executable"
        );
        // The desktop reader keeps an empty stdin pipe open until cancelled.
        // Standalone CLI conversions never touch the caller's stdin.
        let cancelled = Arc::new(AtomicBool::new(false));
        if env::var_os("NOU_READER_PIPE").is_some() {
            let flag = Arc::clone(&cancelled);
            thread::Builder::new().spawn(move || {
                let _ = std::io::stdin().read(&mut [0]);
                flag.store(true, Ordering::Relaxed);
            })?;
        }
        Ok(Self::Tesseract {
            program: path.to_owned(),
            lang: env::var("NOU_OCR_LANG").unwrap_or_else(|_| "eng".into()),
            cancelled,
        })
    }

    pub fn recognize(&self, number: usize, page: &PdfPage<'_>) -> Result<Recognition> {
        let result: Recognition = match self {
            Self::Cache(dir) => read_json(&dir.join(format!("{number}.json")))?,
            Self::Tesseract {
                program,
                lang,
                cancelled,
            } => {
                ensure!(!cancelled.load(Ordering::Relaxed), "OCR cancelled");
                let bitmap = crate::pdf::render(page, 4.0, 3200)?.into_luma8();
                let (w, h) = bitmap.dimensions();
                let sx = page.width().value / w as f32;
                let sy = page.height().value / h as f32;
                // An anonymous file avoids command-line quoting of page paths and
                // blocking on a pipe if Tesseract emits diagnostics before reading.
                let mut input = tempfile::tempfile()?;
                let mut encoder = png::Encoder::new(&mut input, w, h);
                encoder.set_color(png::ColorType::Grayscale);
                encoder.set_depth(png::BitDepth::Eight);
                encoder.set_compression(png::Compression::Fast);
                let mut writer = encoder.write_header()?;
                writer.write_image_data(&bitmap)?;
                writer.finish()?;
                input.rewind()?;
                let dpi = (72.0 / sy).round().clamp(70., 2400.) as u32;
                let mut command = Command::new(program);
                command
                    .args(["stdin", "stdout", "-l", lang, "--dpi", &dpi.to_string()])
                    .args(["--psm", "3", "-c", "tessedit_create_tsv=1"])
                    .stdin(input);
                let data = run_ocr(command, cancelled, Duration::from_secs(120))?;
                parse_tsv(number, &data, sx, sy)?
            }
        };
        ensure!(
            result.page == number,
            "wrong OCR page for PDF page {number}"
        );
        ensure!(
            (0.0..=100.0).contains(&result.confidence),
            "invalid OCR confidence"
        );
        for line in &result.lines {
            let [x, y, right, bottom] = line.bounds;
            ensure!(
                !line.text.trim().is_empty()
                    && x <= right
                    && y <= bottom
                    && line.bounds.iter().all(|v| v.is_finite()),
                "invalid OCR line for PDF page {number}"
            );
        }
        Ok(result)
    }
}

/// Keep the streams off the heap while the child runs. A stalled OCR process
/// must never block the converter on a pipe read or leave a worker behind.
fn run_ocr(mut command: Command, cancelled: &AtomicBool, timeout: Duration) -> Result<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut output = tempfile::tempfile()?;
    let mut errors = tempfile::tempfile()?;
    let mut child = command
        .stdout(output.try_clone()?)
        .stderr(errors.try_clone()?)
        .spawn()
        .context("running local OCR with Tesseract")?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if !cancelled.load(Ordering::Relaxed) && start.elapsed() < timeout => {
                thread::sleep(Duration::from_millis(40));
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                result.context("waiting for Tesseract")?;
                ensure!(!cancelled.load(Ordering::Relaxed), "OCR cancelled");
                bail!("Tesseract timed out after {} seconds", timeout.as_secs());
            }
        }
    };
    if !status.success() {
        errors.rewind()?;
        let mut message = Vec::new();
        errors.take(4096).read_to_end(&mut message)?;
        bail!(
            "Tesseract failed ({status}) {}",
            String::from_utf8_lossy(&message).trim()
        );
    }
    ensure!(
        output.metadata()?.len() <= 16 * 1024 * 1024,
        "Oversized Tesseract response"
    );
    output.rewind()?;
    Ok(std::io::read_to_string(output)?)
}

/// Tesseract emits word records (level 5) in reading order. Group by block,
/// paragraph and line, retaining the bounding box of the entire line.
fn parse_tsv(page: usize, data: &str, sx: f32, sy: f32) -> Result<Recognition> {
    let mut rows = data.lines();
    ensure!(
        rows.next()
            .is_some_and(|s| s.starts_with("level\tpage_num\t")),
        "Tesseract returned no TSV header"
    );
    let mut lines: Vec<Line> = Vec::new();
    let mut previous = None;
    let (mut total, mut words) = (0., 0usize);
    for row in rows {
        if !row.starts_with("5\t") {
            continue;
        }
        let cells: Vec<_> = row.splitn(12, '\t').collect();
        ensure!(cells.len() == 12, "invalid Tesseract word row");
        let text = cells[11].trim();
        if text.is_empty() {
            continue;
        }
        let key = (cells[2], cells[3], cells[4]);
        let x = cells[6].parse::<u32>()? as f32 * sx;
        let y = cells[7].parse::<u32>()? as f32 * sy;
        let right = x + cells[8].parse::<u32>()? as f32 * sx;
        let bottom = y + cells[9].parse::<u32>()? as f32 * sy;
        if previous == Some(key) {
            let line = lines.last_mut().unwrap();
            line.text.push(' ');
            line.text.push_str(text);
            let [a, b, c, d] = line.bounds;
            line.bounds = [a.min(x), b.min(y), c.max(right), d.max(bottom)];
        } else {
            lines.push(Line {
                text: text.to_owned(),
                bounds: [x, y, right, bottom],
                first: cells[4] == "1",
            });
            previous = Some(key);
        }
        let confidence = cells[10].parse::<f32>()?;
        ensure!(
            (0.0..=100.0).contains(&confidence),
            "invalid Tesseract word confidence"
        );
        total += confidence;
        words += 1;
    }
    Ok(Recognition {
        page,
        lines,
        confidence: (total / words.max(1) as f32).round(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tsv_uses_physical_page_and_point_coordinates() {
        let data = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                    5\t1\t1\t1\t1\t1\t12\t6\t6\t4\t91.0\tOne\n\
                    5\t1\t1\t1\t1\t2\t22\t4\t6\t5\t80.5\ttwo\n\
                    5\t1\t1\t1\t2\t1\t10\t12\t7\t4\t86.5\tThree\n\
                    5\t1\t2\t1\t1\t1\t10\t22\t7\t4\t90.0\tΩ\n";
        let result = parse_tsv(17, data, 0.5, 0.25).unwrap();
        assert_eq!(result.page, 17);
        assert_eq!(result.confidence, 87.);
        assert_eq!(result.lines.len(), 3);
        assert_eq!(result.lines[0].text, "One two");
        assert_eq!(result.lines[0].bounds, [6., 1., 14., 2.5]);
        assert!(!result.lines[1].first);
        assert!(result.lines[2].first);
        assert_eq!(result.lines[2].text, "Ω");
        assert!(parse_tsv(1, "wrong output", 1., 1.).is_err());
        assert!(parse_tsv(1, &data.replace("91.0", "102.0"), 1., 1.).is_err());
        assert!(parse_tsv(1, &data.replace("22", "-22"), 1., 1.).is_err());
    }

    #[test]
    fn mismatched_cache_is_rejected_before_reading_pages() {
        let cache = tempfile::tempdir().unwrap();
        fs::write(
            cache.path().join("source.json"),
            r#"{"source":"a","pages":3}"#,
        )
        .unwrap();
        assert!(Engine::open(cache.path(), "a", 3).is_ok());
        assert!(Engine::open(cache.path(), "b", 3).is_err());
        assert!(Engine::open(cache.path(), "a", 4).is_err());
    }
}
