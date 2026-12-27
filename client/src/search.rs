//! Launch the reader or a quoted Google query without accepting commands from the page.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use url::Url;

const MAX_CHARS: usize = 2048;

// The client exchanges only these IDs. Never look up a supplied name in PATH.
type Browser = (&'static str, &'static str, &'static [&'static str]);

#[cfg(windows)]
const BROWSERS: &[Browser] = &[
    (
        "chrome",
        "Google Chrome",
        &[r"Google\Chrome\Application\chrome.exe"],
    ),
    (
        "edge",
        "Microsoft Edge",
        &[r"Microsoft\Edge\Application\msedge.exe"],
    ),
    (
        "firefox",
        "Mozilla Firefox",
        &[r"Mozilla Firefox\firefox.exe"],
    ),
    (
        "brave",
        "Brave",
        &[r"BraveSoftware\Brave-Browser\Application\brave.exe"],
    ),
    (
        "chromium",
        "Chromium",
        &[r"Chromium\Application\chrome.exe"],
    ),
    ("vivaldi", "Vivaldi", &[r"Vivaldi\Application\vivaldi.exe"]),
    (
        "opera",
        "Opera",
        &[r"Opera\opera.exe", r"Opera\launcher.exe"],
    ),
];

#[cfg(not(windows))]
const BROWSERS: &[Browser] = &[
    (
        "chrome",
        "Google Chrome",
        &[
            "google-chrome",
            "google-chrome-stable",
            "google/chrome/google-chrome",
            "com.google.Chrome",
        ],
    ),
    (
        "edge",
        "Microsoft Edge",
        &[
            "microsoft-edge",
            "microsoft-edge-stable",
            "microsoft/msedge/msedge",
            "com.microsoft.Edge",
        ],
    ),
    (
        "firefox",
        "Mozilla Firefox",
        &[
            "firefox",
            "firefox-esr",
            "firefox/firefox",
            "org.mozilla.firefox",
        ],
    ),
    (
        "brave",
        "Brave",
        &[
            "brave-browser",
            "brave",
            "brave-browser-stable",
            "brave.com/brave/brave-browser",
            "com.brave.Browser",
        ],
    ),
    (
        "chromium",
        "Chromium",
        &["chromium", "chromium-browser", "org.chromium.Chromium"],
    ),
    (
        "vivaldi",
        "Vivaldi",
        &["vivaldi", "vivaldi-stable", "com.vivaldi.Vivaldi"],
    ),
    ("opera", "Opera", &["opera", "com.opera.Opera"]),
];

#[cfg(windows)]
fn roots() -> Vec<PathBuf> {
    let mut roots: Vec<_> = [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "LOCALAPPDATA",
    ]
    .into_iter()
    .filter_map(std::env::var_os)
    .map(PathBuf::from)
    .collect();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join("Programs"));
    }
    roots
}

#[cfg(not(windows))]
fn roots() -> Vec<PathBuf> {
    let mut roots: Vec<_> = [
        "/usr/bin",
        "/usr/local/bin",
        "/snap/bin",
        "/opt",
        "/var/lib/flatpak/exports/bin",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")));
    if let Some(data) = data {
        roots.push(data.join("flatpak/exports/bin"));
    }
    roots
}

fn executable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    if !path.is_absolute() || !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    true
}

fn installed(roots: &[PathBuf], names: &[&str]) -> Option<PathBuf> {
    roots
        .iter()
        .flat_map(|root| names.iter().map(|name| root.join(name)))
        .find(|path| executable(path))
}

pub fn browsers() -> Vec<Value> {
    let mut choices = vec![json!({"id":"default", "label":"System default"})];
    let roots = roots();
    for &(id, label, names) in BROWSERS {
        if installed(&roots, names).is_some() {
            choices.push(json!({"id":id,"label":label}));
        }
    }
    choices
}

fn selected_browser(id: &str) -> Result<PathBuf> {
    let &(_, _, names) = BROWSERS
        .iter()
        .find(|b| b.0 == id)
        .context("Unsupported browser")?;
    installed(&roots(), names).context("The selected browser is no longer installed")
}

fn google_phrase(text: &str) -> Result<Url> {
    ensure!(!text.trim().is_empty(), "Select text to search");
    ensure!(
        text.chars().count() <= MAX_CHARS,
        "Select at most {MAX_CHARS} characters"
    );
    let mut url = Url::parse("https://www.google.com/search")?;
    url.query_pairs_mut()
        .append_pair("q", &format!("\"{text}\""));
    Ok(url)
}

pub fn search(browser: &str, text: &str) -> Result<()> {
    let url = google_phrase(text)?;
    match browser {
        "default" => system_browser(&url),
        id => launch(&mut Command::new(selected_browser(id)?), &url),
    }
}

fn reader_url(url: &str) -> Result<Url> {
    let url = Url::parse(url)?;
    ensure!(
        url.scheme() == "http"
            && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
            && url.username().is_empty()
            && url.password().is_none(),
        "Expected a local reader address"
    );
    Ok(url)
}

/// Open the local reader only. The search destination is built separately above.
pub fn open_default(url: &str) -> Result<()> {
    system_browser(&reader_url(url)?)
}

fn launch(command: &mut Command, url: &Url) -> Result<()> {
    let child = command
        .arg(url.as_str())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("Could not open the selected browser")?;
    // A new browser can outlive the reader. Reap short-lived launchers asynchronously.
    #[cfg(unix)]
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
    });
    #[cfg(not(unix))]
    drop(child);
    Ok(())
}

#[cfg(not(windows))]
fn system_browser(url: &Url) -> Result<()> {
    for path in [
        "/usr/bin/xdg-open",
        "/usr/local/bin/xdg-open",
        "/usr/bin/gio",
    ] {
        if executable(Path::new(path)) {
            let mut command = Command::new(path);
            if path.ends_with("/gio") {
                command.arg("open");
            }
            return launch(&mut command, url);
        }
    }
    anyhow::bail!("No system browser launcher found (xdg-open or gio)")
}

#[cfg(windows)]
fn system_browser(url: &Url) -> Result<()> {
    use std::{ffi::c_void, ptr};
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            window: *mut c_void,
            verb: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> *mut c_void;
    }
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = url.as_str().encode_utf16().chain([0]).collect();
    // SAFETY: Both UTF-16 buffers are NUL-terminated and live for the call. There
    // are no parameters or command interpreter. Windows resolves the URL handler.
    let status = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            1,
        )
    } as isize;
    ensure!(
        status > 32,
        "Windows could not open the default browser ({status})"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_is_one_quoted_value_with_exact_unicode_and_punctuation() {
        let text = " 月 e\u{301} + \"C++\"?&q=x#50% / \r\n 🔭 ";
        let url = google_phrase(text).unwrap();
        assert_eq!(url.origin().ascii_serialization(), "https://www.google.com");
        assert_eq!(url.path(), "/search");
        assert!(url.fragment().is_none());
        assert_eq!(url.query_pairs().count(), 1);
        let (key, phrase) = url.query_pairs().next().unwrap();
        assert_eq!(key, "q");
        assert_eq!(phrase, format!("\"{text}\""));
        assert_eq!(
            google_phrase("a+b & c").unwrap().as_str(),
            "https://www.google.com/search?q=%22a%2Bb+%26+c%22"
        );
    }

    #[test]
    fn selection_limits_count_unicode_characters() {
        assert!(google_phrase(" \r\n\t").is_err());
        assert!(google_phrase(&"🌗".repeat(MAX_CHARS)).is_ok());
        assert!(google_phrase(&"🌗".repeat(MAX_CHARS + 1)).is_err());
    }

    #[test]
    fn reader_launch_requires_a_local_http_origin() {
        for url in [
            "http://127.0.0.1:41851",
            "http://localhost:8181/",
            "http://[::1]:8080/",
        ] {
            assert!(reader_url(url).is_ok());
        }
        for url in [
            "https://www.google.com/search?q=test",
            "http://localhost.example.org",
            "http://127.0.0.1@example.org",
            "http://user@localhost",
            "file:///book",
            "javascript:alert(1)",
            "--flag",
        ] {
            assert!(reader_url(url).is_err());
        }
    }

    #[test]
    fn only_known_ids_are_offered_and_unknown_programs_are_rejected() {
        let choices = browsers();
        assert_eq!(choices[0], json!({"id":"default","label":"System default"}));
        for choice in &choices[1..] {
            assert_eq!(choice.as_object().unwrap().len(), 2);
            let path = selected_browser(choice["id"].as_str().unwrap()).unwrap();
            assert!(executable(&path));
        }
        for id in [
            "",
            "/bin/sh",
            "chrome --flag",
            "cmd.exe",
            "https://example.org",
        ] {
            assert!(selected_browser(id).is_err());
        }
    }
}
