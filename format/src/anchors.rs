use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::ops::Range;

/// Only execution uses byte offsets. Interchange uses a verbatim quote and adjacent text.
pub fn locate(text: &str, selector: &Value) -> Result<Range<usize>> {
    let quote = selector["quote"]
        .as_str()
        .filter(|q| !q.is_empty())
        .context("missing quote")?;
    let prefix = selector["prefix"].as_str().unwrap_or("");
    let suffix = selector["suffix"].as_str().unwrap_or("");
    let full = [prefix, quote, suffix].concat();
    let start = text.find(&full).context("quote or context not found")?;
    ensure!(
        text.rfind(&full) == Some(start),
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
    let mut width = 6;
    loop {
        let mut left = span.start.saturating_sub(width);
        let mut right = (span.end + width).min(text.len());
        while !text.is_char_boundary(left) {
            left -= 1;
        }
        while !text.is_char_boundary(right) {
            right += 1;
        }
        for (a, b) in [(left, span.end), (span.start, right), (left, right)] {
            if unique(&text[a..b]) {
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
