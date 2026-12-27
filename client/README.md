# Reader

[Download Logophage 1.0.0](https://github.com/bwoff11/logophage/releases/tag/v1.0.0) for x86-64. Every release build includes the reader, the `nou` converter and PDFium.

- **Windows** — Run the MSI and open Logophage from Start, or extract the entire ZIP and open `Logophage.exe`. The reader uses WebView2.
- **Linux** — Install the DEB or RPM and open Logophage from the application menu. You can also make the AppImage executable or unpack the tarball and run `./logophage`. Use `--appimage-extract-and-run` if FUSE is unavailable.

Linux opens the system browser through `xdg-open` or `gio`. The server binds to `127.0.0.1:41851` and exits after ten idle minutes. To choose a port, run `logophage --serve 41852` and open the printed URL. Each port has separate browser storage.

## Library location

| Build | Books, notebooks and reports |
| --- | --- |
| Windows MSI | `%LOCALAPPDATA%\Logophage\books` |
| Linux DEB, RPM or AppImage | `$XDG_DATA_HOME/logophage/books` or `~/.local/share/logophage/books` |
| Portable ZIP or tarball | `books/` beside the executable |
| Source checkout | `books/` at the repository root |

Installed builds create the directory on first import. To move an existing library, close the reader and copy the contents of `books/` into the new location. Keep a backup. Portable builds need a writable folder. Browser preferences and progress stay in the original profile.

## From source

Double-click **Logophage.cmd** on Windows or run `./logophage` on Linux. The launcher uses `bin/` or builds both binaries with Rust 1.87+. Close the reader and pass `--rebuild` after editing source files. For [PDF import](../format/PDF.md), place PDFium beside the converter or set `NOU_PDFIUM`.

## Library

Drop files anywhere in the reader, or choose **Add books**. Expand **Book details** to supply known credits, language or title before importing. Each file can be up to 512 MiB. Individual converters have additional limits. A rejected file leaves the rest of the queue intact. **Hide** keeps importing in the background. Click the progress indicator to return. **Review conversion** opens the grouped report.

- Use EPUB for structured books, [FB2](../format/README.md#import-fictionbook-2) for plain FictionBook XML, or a single HTML or text file. Extract zipped FB2 files first.
- [PDF](../format/PDF.md) requires PDFium. OCR is optional and runs locally with Tesseract. Inspect the reported pages against the scans.
- Add an existing `.nou` directly or put it in `books/` and refresh the shelf.

Click **Logophage** or press **L** to return to the library. Right-click a book, press **Shift+F10** on it or choose **…** to inspect it, pin it, change reading status or assign collections.

- **Inspect** shows the original cover and credits. **Edit shelf details** corrects the displayed title and authors in this profile. Choosing a cloth jacket changes the cover in the library and sidebar. The file and its citations stay intact.
- **Collections** can hold the same book in several lists. Search while checking books, then save the set. Removing a collection keeps its books.
- **Filters** narrow the view by status, author and available scans. Click a column heading in list view to sort. Click it again to reverse. Pinned books stay first.

Search **Titles** for a book or author. **Full text** searches the filtered shelf. **Notes** searches your highlights and comments. Select **Highlights** in the sidebar to browse all saved passages.

Open a result and press **Alt+←** to return to the list with the previous reading position and status restored. Use **L** to keep the new place.

The library and reader share a sidebar width. Drag the divider or focus it and use **←** and **→**. Double-click the divider or press **Enter** to reset. In a narrow window both sidebars open as drawers.

## Reading

| Action | Control |
| --- | --- |
| Library | **L** |
| Add books | **Ctrl+O** |
| Search the book or library | **Ctrl+F** |
| Select the current match in the book | **Enter** |
| Next or previous match | **F3** or **Shift+F3** |
| Jump to a page or paste one exact citation | **Ctrl+G** |
| Turn a page or spread | **←** or **→** |
| Read one screen in either direction | **Space** or **Shift+Space** |
| Back or forward after a jump | **Alt+←** or **Alt+→** |
| Enlarge, shrink or reset type | **+**, **−** or **0** |
| Toggle bookmark | **B** |
| Toggle focus mode | **F** |
| Save a note | **Ctrl+Enter** |
| Shortcuts | **?** |

**Go to** accepts a printed label, `#12` for file page 12, or `50%` for the nearest page halfway through the edition. Editions without print pages use reading locations. Pick **Scroll**, **Page** or **Spread** under **Aa**. A spread falls back to a single column when the window is narrow.

Hover over the progress line to preview a chapter and passage. Drag and release to jump. **Esc** cancels a drag. Use the arrow keys on the focused slider for fine adjustment.

**Aa** opens settings next to the book on wide screens. Choose a system typeface, adjust spacing or customize the four colors of a theme. **Reset** restores the text and layout. **Reset colors** restores the selected palette. The [bundled typefaces](fonts/) work offline.

Bookmarks follow the text through reflow. Save several places in a single long paragraph. Text and Scan share one bookmark per printed page.

Click the percentage to cycle through progress and time remaining in the chapter or book. Time is an estimate at 240 words per minute. **Compare** follows the printed page alongside the text when space permits. Click the image to enlarge it. Use Enter or Space on a focused image to zoom.

Read aloud uses only voices the system identifies as local. Support depends on the WebView or browser and installed voices. Select text before starting playback to start at that passage.

## Notes and citations

Select a passage to highlight it, write a note or copy its exact citation. Press **Tab** to reach these actions. From a book search, press **Enter** to jump to a match and **Enter** again to select its text. **Notes** filters by quote, note, chapter and color. Copy the visible entries as Markdown or their citations as JSON Lines. Use **Open citation** in the library to resolve a single selector against the matching edition.

The notebook is a private plain-text file beside the edition, named `Title.nou.notes.jsonl`. Back it up with the matching `.nou`. The reader checks the on-disk revision before saving. If another window edited the same notebook, copy your draft and reopen the book before retrying.

Keep superseded editions in `books/previous/` for older citations. The reader can reuse progress and page bookmarks for a matching work and page count. Exact highlights stay with their original edition. Preferences, progress, bookmarks, pins and collections live in this WebView or browser profile. If storage is full or blocked, a warning appears in **Settings**. The reader keeps unsaved positions for the current window. Bookmark and collection edits report a failure if they cannot be saved.

Search stays local. **Search Google** sends a quoted selection of up to 2,048 characters through the browser chosen under **Aa**.

[UI tests](tests/README.md) · [Format](../format/README.md)
