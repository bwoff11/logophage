use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Only execution uses byte offsets. Interchange uses a verbatim quote and adjacent text.
pub fn locate(text: &str, selector: &Value) -> Result<Range<usize>> {
    let quote = selector["quote"]
        .as_str()
        .filter(|q| !q.is_empty())
        .context("missing quote")?;
    let prefix = selector["prefix"].as_str().unwrap_or("");
    let suffix = selector["suffix"].as_str().unwrap_or("");
    // Most marks are already unique and need no extra string allocation.
    let joined;
    let full = if prefix.is_empty() && suffix.is_empty() {
        quote
    } else {
        joined = [prefix, quote, suffix].concat();
        &joined
    };
    let start = text.find(full).context("quote or context not found")?;
    ensure!(
        text.rfind(full) == Some(start),
        "ambiguous quote, add an exact prefix or suffix"
    );
    let from = start + prefix.len();
    Ok(from..from + quote.len())
}

pub fn selector(text: &str, span: Range<usize>) -> Result<Value> {
    let quote = text
        .get(span.clone())
        .filter(|q| !q.is_empty())
        .context("invalid span")?;
    let unique = |s: &str| text.find(s) == text.rfind(s);
    if unique(quote) {
        return Ok(json!({"quote": quote}));
    }
    // Grow only the disambiguating context. Keep the selected range verbatim,
    // even when the caller intentionally searched for part of a grapheme.
    let mut before = text[..span.start].graphemes(true).rev();
    let mut after = text[span.end..].graphemes(true);
    let (mut left, mut right) = (span.start, span.end);
    let mut width = 6;
    loop {
        while span.start - left < width {
            let Some(grapheme) = before.next() else { break };
            left -= grapheme.len();
        }
        while right - span.end < width {
            let Some(grapheme) = after.next() else { break };
            right += grapheme.len();
        }
        for (a, b) in [(left, span.end), (span.start, right), (left, right)] {
            if (a != span.start || b != span.end) && unique(&text[a..b]) {
                let mut result = json!({"quote":quote});
                if a != span.start {
                    result["prefix"] = text[a..span.start].into();
                }
                if b != span.end {
                    result["suffix"] = text[span.end..b].into();
                }
                return Ok(result);
            }
        }
        width *= 2;
    }
}
