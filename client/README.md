# Reader

Put editions in `books/`. Start **Logophage.cmd** on Windows or `./logophage` on Linux. The launcher uses the local executable in `bin/`. Pass `--rebuild` after changing the source. Close the reader first.

Windows uses WebView2. Linux opens the system browser with `xdg-open` or `gio`. Its server listens on `127.0.0.1:41851` and exits after ten idle minutes. Preferences, progress and bookmarks belong to the local WebView or browser profile.

## Controls

| Action | Control |
| --- | --- |
| Open the library | Click **Logophage** or the book title |
| Inspect an edition | Right-click its cover or use **…** |
| Find in the open book | **Ctrl+F** |
| Turn a page | **←** or **→** |
| Jump to print or file page | Click the page number. Enter a label or `#` and a file page number. |
| Return from a contents link | **Alt+←** |
| Toggle focus mode | **F** |
| Change type, colors or search browser | **Aa** |
| Copy a verified selector | Select a passage in one text block and choose **Copy citation** |

The library filters by reading status, author and available scans. Sort by title, author, recent reading or progress. **Scan** shows the original page when the edition includes one.

**Search Google** sends a quoted selection of up to 2,048 characters through the chosen browser. Local search stays on the device.

Keep superseded editions in `books/previous/` for old citations. The reader can reuse a previous position and bookmarks when the work and page count match.

[UI tests](tests/README.md) · [Format](../format/README.md)
