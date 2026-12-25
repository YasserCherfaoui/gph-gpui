use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;

use gph_core::highlight_code;

use crate::theme::Palette;

/// Fast hash key for caching fenced code-block `syntect` highlights.
pub fn lines_hash(lines: &[String]) -> u64 {
    let mut h = DefaultHasher::new();
    lines.hash(&mut h);
    h.finish()
}

/// Compute non-overlapping byte-range `(range, rgb)` syntax runs for a single Markdown line.
/// Guarantees every byte in `0..line.len()` is covered cleanly on UTF-8 char boundaries.
pub fn build_markdown_runs(line: &str, pal: &Palette, dark: bool) -> Vec<(Range<usize>, u32)> {
    if line.is_empty() {
        return Vec::new();
    }
    let code_fg = if dark { 0x7dd3fc } else { 0x0369a1 };
    let link_fg = pal.accent_bright;
    let tag_fg = pal.tag;
    let quote_fg = pal.muted;
    let rule_fg = pal.muted;

    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();

    // Horizontal rule or frontmatter fence
    if trimmed == "---" || trimmed == "***" || trimmed == "___" {
        return vec![(0..line.len(), rule_fg)];
    }

    // Fenced code delimiter line
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        return vec![(0..line.len(), pal.muted)];
    }

    // Headings (# .. ######)
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes)
        && trimmed[hashes..].starts_with(' ')
    {
        let marker_end = indent + hashes + 1;
        let text_fg = if hashes <= 2 { pal.accent_bright } else { pal.accent };
        let mut runs = vec![(0..marker_end.min(line.len()), pal.muted)];
        if marker_end < line.len() {
            runs.push((marker_end..line.len(), text_fg));
        }
        return runs;
    }

    // Blockquote
    if trimmed.starts_with("> ") || trimmed == ">" {
        let marker_end = (indent + if trimmed == ">" { 1 } else { 2 }).min(line.len());
        let mut runs = vec![(0..marker_end, pal.accent)];
        if marker_end < line.len() {
            runs.push((marker_end..line.len(), quote_fg));
        }
        return runs;
    }

    let mut runs: Vec<(Range<usize>, u32)> = Vec::new();
    let mut i = 0usize;

    // Leading list / task marker
    if let Some(prefix_len) = leading_list_marker_len(trimmed) {
        let end = indent + prefix_len;
        if end > 0 {
            runs.push((0..end, pal.accent));
            i = end;
        }
    }

    let bytes = line.as_bytes();
    let len = line.len();
    let mut plain_start = i;

    let flush_plain = |runs: &mut Vec<(Range<usize>, u32)>, start: usize, end: usize| {
        if end > start {
            runs.push((start..end, pal.text));
        }
    };

    while i < len {
        // Inline code: `...`
        if bytes[i] == b'`' {
            if let Some(rel_end) = line[i + 1..].find('`') {
                let end = i + 1 + rel_end + 1;
                flush_plain(&mut runs, plain_start, i);
                runs.push((i..end, code_fg));
                i = end;
                plain_start = i;
                continue;
            }
        }

        // Embed ![[...]]
        if line[i..].starts_with("![[") {
            if let Some(rel_end) = line[i + 3..].find("]]") {
                let end = i + 3 + rel_end + 2;
                flush_plain(&mut runs, plain_start, i);
                runs.push((i..end, link_fg));
                i = end;
                plain_start = i;
                continue;
            }
        }

        // Wiki-link [[...]]
        if line[i..].starts_with("[[") {
            if let Some(rel_end) = line[i + 2..].find("]]") {
                let end = i + 2 + rel_end + 2;
                flush_plain(&mut runs, plain_start, i);
                runs.push((i..end, link_fg));
                i = end;
                plain_start = i;
                continue;
            }
        }

        // Bold **...**
        if line[i..].starts_with("**") {
            if let Some(rel_end) = line[i + 2..].find("**") {
                if rel_end > 0 {
                    let end = i + 2 + rel_end + 2;
                    flush_plain(&mut runs, plain_start, i);
                    runs.push((i..i + 2, pal.muted));
                    runs.push((i + 2..end - 2, pal.accent_bright));
                    runs.push((end - 2..end, pal.muted));
                    i = end;
                    plain_start = i;
                    continue;
                }
            }
        }

        // Strikethrough ~~...~~
        if line[i..].starts_with("~~") {
            if let Some(rel_end) = line[i + 2..].find("~~") {
                if rel_end > 0 {
                    let end = i + 2 + rel_end + 2;
                    flush_plain(&mut runs, plain_start, i);
                    runs.push((i..end, pal.muted));
                    i = end;
                    plain_start = i;
                    continue;
                }
            }
        }

        // Tag #foo (preceded by start-of-line or whitespace)
        if bytes[i] == b'#' {
            let prev_ok = i == 0
                || line[..i]
                    .chars()
                    .next_back()
                    .map(|c| c.is_whitespace())
                    .unwrap_or(true);
            if prev_ok && i + 1 < len {
                let after = &line[i + 1..];
                let tag_len = after
                    .char_indices()
                    .take_while(|(_, c)| {
                        c.is_alphanumeric() || *c == '_' || *c == '-' || *c == '/'
                    })
                    .last()
                    .map(|(idx, c)| idx + c.len_utf8())
                    .unwrap_or(0);
                if tag_len > 0 {
                    let end = i + 1 + tag_len;
                    flush_plain(&mut runs, plain_start, i);
                    runs.push((i..end, tag_fg));
                    i = end;
                    plain_start = i;
                    continue;
                }
            }
        }

        // Advance one full UTF-8 character.
        let step = line[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        i += step;
    }

    flush_plain(&mut runs, plain_start, len);
    runs
}

fn leading_list_marker_len(trimmed: &str) -> Option<usize> {
    if trimmed.starts_with("- [ ] ") || trimmed.starts_with("- [x] ") || trimmed.starts_with("- [X] ")
    {
        return Some(6);
    }
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return Some(2);
    }
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && trimmed[digits..].starts_with(". ") {
        return Some(digits + 2);
    }
    None
}

/// Highlight all fenced code blocks in the buffer using `gph_core::highlight_code` (`syntect`).
/// Returns a map from buffer row index -> byte-range `(range, rgb)` runs.
pub fn build_fenced_code_runs(
    lines: &[String],
    dark: bool,
) -> HashMap<usize, Vec<(Range<usize>, u32)>> {
    let mut map: HashMap<usize, Vec<(Range<usize>, u32)>> = HashMap::new();
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if let Some(info) = trimmed.strip_prefix("```") {
            let lang = info.split_whitespace().next().unwrap_or("");
            let start = i + 1;
            let mut end = start;
            while end < lines.len() && !lines[end].trim_start().starts_with("```") {
                end += 1;
            }
            if end > start {
                let code = lines[start..end].join("\n");
                let highlighted = highlight_code(lang, &code, dark);
                for (offset, spans) in highlighted.into_iter().enumerate() {
                    let row = start + offset;
                    if row >= end {
                        break;
                    }
                    let line_len = lines[row].len();
                    let mut byte = 0usize;
                    let mut runs = Vec::new();
                    for span in spans {
                        let s_len = span.text.trim_end_matches('\n').len();
                        if s_len == 0 {
                            continue;
                        }
                        let next = (byte + s_len).min(line_len);
                        if next > byte {
                            runs.push((byte..next, span.rgb));
                            byte = next;
                        }
                    }
                    if !runs.is_empty() {
                        map.insert(row, runs);
                    }
                }
            }
            i = if end < lines.len() { end + 1 } else { end };
        } else {
            i += 1;
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_heading_wikilink_tag_and_code() {
        let pal = Palette::dark();
        let h = build_markdown_runs("## Hello", &pal, true);
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].0, 0..3);
        assert_eq!(h[1].0, 3..8);

        let line = "See [[Note]] and `code` #rust";
        let runs = build_markdown_runs(line, &pal, true);
        assert_eq!(runs.last().unwrap().0.end, line.len());
        assert!(runs.iter().any(|(r, _)| &line[r.clone()] == "[[Note]]"));
        assert!(runs.iter().any(|(r, _)| &line[r.clone()] == "`code`"));
        assert!(runs.iter().any(|(r, _)| &line[r.clone()] == "#rust"));
    }

    #[test]
    fn highlights_fenced_rust_code_block() {
        let lines = vec![
            "```rust".to_string(),
            "fn main() {}".to_string(),
            "```".to_string(),
        ];
        let map = build_fenced_code_runs(&lines, true);
        assert!(map.contains_key(&1));
        assert!(!map[&1].is_empty());
    }

    #[test]
    fn handles_unicode_without_panicking() {
        let pal = Palette::dark();
        let line = "مرحبا [[ملاحظة]] #عربي 🚀 `ok`";
        let runs = build_markdown_runs(line, &pal, true);
        assert_eq!(runs.last().unwrap().0.end, line.len());
    }

    #[test]
    fn lines_hash_changes_on_edit() {
        let a = vec!["```rs".to_string(), "let x = 1;".to_string()];
        let b = vec!["```rs".to_string(), "let x = 2;".to_string()];
        assert_eq!(lines_hash(&a), lines_hash(&a));
        assert_ne!(lines_hash(&a), lines_hash(&b));
    }
}
