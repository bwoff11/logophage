# Reader

Run **Logophage.cmd** on Windows or `./logophage` on Linux. The launcher looks for the reader and converter in `bin/`. A source build requires Rust 1.87 or newer. Close the reader and pass `--rebuild` after editing source files.

Windows uses WebView2. Linux opens the system browser through `xdg-open` or `gio`. The server binds to `127.0.0.1:41851` and exits after ten idle minutes. For another library, run `./logophage --serve 41852` and open the printed URL. Each port has separate browser storage.

## Library

Drop files anywhere in the reader, or choose **Add books**. Expand **Book details** to supply known credits, language or title before importing. Each file can be up to 512 MiB. Individual converters have additional limits. A rejected file leaves the rest of the queue intact.

- Use EPUB for structured books, [FB2](../format/README.md#import-fictionbook-2) for plain FictionBook XML, or a single HTML or text file. Extract zipped FB2 files first.
- [PDF](../format/PDF.md) requires PDFium. OCR is optional and runs locally with Tesseract. Inspect the reported pages against the scans.
- Add an existing `.nou` directly or put it in `books/` and refresh the shelf.

Click **Logophage** to return to the library. Right-click a cover or choose **…** to inspect an edition, pin it, change its reading status or assign collections. A cloth jacket changes the shelf and sidebar. **Inspect** shows the original cover and credits. Choose **Edit shelf details** to correct the displayed title or author names in this profile. The file and its citations stay intact.

Choose **Full text** in the search box to search the filtered shelf. Open a matching passage. **Alt+←** returns to the results and restores the previous reading position and status.

## Reading

| Action | Control |
| --- | --- |
| Library | **L** |
| Add books | **Ctrl+O** |
| Search the book | **Ctrl+F** |
| Next or previous match | **F3** or **Shift+F3** |
| Jump to a page or paste one exact citation | **Ctrl+G** |
| Turn a page or spread | **←** or **→** |
| Read one screen in either direction | **Space** or **Shift+Space** |
| Return after a jump | **Alt+←** |
| Enlarge, shrink or reset type | **+**, **−** or **0** |
| Toggle bookmark | **B** |
| Toggle focus mode | **F** |
| Save a note | **Ctrl+Enter** |
| Shortcuts | **?** |

**Go to** accepts a printed label, `#12` for file page 12, or `50%` for the nearest page halfway through the edition. Editions without print pages use reading locations. Pick **Scroll**, **Page** or **Spread** under **Aa**. A spread falls back to a single column when the window is narrow.

Bookmarks follow the text through reflow. Save several places in a single long paragraph. Text and Scan share one bookmark per printed page.

Click the percentage to cycle through progress and time remaining in the chapter or book. Time is an estimate at 240 words per minute. **Compare** follows the printed page alongside the text when space permits. Click the image to enlarge it. Use Enter or Space on a focused image to zoom.

Read aloud uses only voices the system identifies as local. Support depends on the WebView or browser and installed voices. Select text before starting playback to start at that passage.

## Notes and citations

Select a passage to highlight it, write a note or copy its exact citation. **Notes** filters by quote, note, chapter and color. Copy the visible entries as Markdown or their citations as JSON Lines. Use **Open citation** in the library to resolve a single selector against the matching edition.

The notebook is a private plain-text file beside the edition, named `Title.nou.notes.jsonl`. Back it up with the matching `.nou`. The reader checks the on-disk revision before saving. If another window edited the same notebook, copy your draft and reopen the book before retrying.

Keep superseded editions in `books/previous/` for older citations. The reader can reuse progress and page bookmarks for a matching work and page count. Exact highlights stay with their original edition. Preferences, progress, bookmarks, pins and collections live in this WebView or browser profile.

Search stays local. **Search Google** sends a quoted selection of up to 2,048 characters through the browser chosen under **Aa**.

[UI tests](tests/README.md) · [Format](../format/README.md)
