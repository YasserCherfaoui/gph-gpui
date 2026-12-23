use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// An inline styled span inside a Markdown preview block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineSpan {
    Plain(String),
    Bold(String),
    Italic(String),
    Code(String),
    Strike(String),
    WikiLink { target: String, label: String },
    FootnoteRef(String),
}

/// A parsed block for native GPUI Markdown preview rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph {
        spans: Vec<InlineSpan>,
    },
    CodeBlock {
        lang: String,
        text: String,
    },
    Mermaid {
        source: String,
    },
    BlockQuote {
        text: String,
    },
    Callout {
        kind: String,
        title: String,
        body: String,
    },
    MathBlock {
        expr: String,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    TaskItem {
        checked: bool,
        match_text: String,
        spans: Vec<InlineSpan>,
    },
    FootnoteDef {
        label: String,
        text: String,
    },
    Embed {
        target: String,
        heading: Option<String>,
        alias: Option<String>,
    },
    ListItem {
        ordered: bool,
        index: usize,
        spans: Vec<InlineSpan>,
    },
    Rule,
}

/// Parse a Markdown document into renderable preview blocks with inline styling,
/// tables, callouts (`> [!NOTE]`), interactive task items, math blocks (`$$...$$`), and footnotes.
pub fn parse_preview_blocks(markdown: &str) -> Vec<PreviewBlock> {
    let mut blocks = Vec::new();
    let mut current_heading: Option<u8> = None;
    let mut in_code_block = false;
    let mut code_lang = String::new();
    let mut in_blockquote = false;
    let mut list_stack: Vec<Option<u64>> = Vec::new();
    let mut in_item = false;
    let mut item_task: Option<bool> = None;
    let mut bold = false;
    let mut italic = false;
    let mut strike = false;
    let mut text_buf = String::new();
    let mut span_buf: Vec<InlineSpan> = Vec::new();

    // Table state
    let mut in_table = false;
    let mut in_table_head = false;
    let mut table_headers: Vec<String> = Vec::new();
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut current_cell = String::new();

    // Footnote definition state
    let mut current_footnote: Option<String> = None;
    let mut footnote_buf = String::new();

    let flush_inline = |buf: &mut Vec<InlineSpan>, out: &mut Vec<PreviewBlock>, quoted: bool| {
        if buf.is_empty() {
            return;
        }
        let raw_spans = std::mem::take(buf);
        if !quoted {
            let raw_plain = spans_to_plain(&raw_spans);
            let raw_trimmed = raw_plain.trim();
            if raw_trimmed.starts_with("$$")
                && raw_trimmed.ends_with("$$")
                && raw_trimmed.len() >= 4
            {
                let expr = raw_trimmed[2..raw_trimmed.len() - 2].trim().to_string();
                out.push(PreviewBlock::MathBlock { expr });
                return;
            }
            if let Some((target, heading, alias)) = parse_standalone_embed(raw_trimmed) {
                out.push(PreviewBlock::Embed {
                    target,
                    heading,
                    alias,
                });
                return;
            }
        }
        let spans = expand_wiki_links(raw_spans);
        if quoted {
            let text = spans_to_plain(&spans);
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                if let Some((kind, title, body)) = parse_callout(trimmed) {
                    out.push(PreviewBlock::Callout { kind, title, body });
                } else {
                    out.push(PreviewBlock::BlockQuote {
                        text: trimmed.to_string(),
                    });
                }
            }
        } else {
            out.push(PreviewBlock::Paragraph { spans });
        }
    };

    let options = Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES;

    for event in Parser::new_ext(markdown, options) {
        match event {
            Event::Start(Tag::Table(_)) => {
                flush_inline(&mut span_buf, &mut blocks, in_blockquote);
                in_table = true;
                table_headers.clear();
                table_rows.clear();
            }
            Event::End(TagEnd::Table) => {
                in_table = false;
                if !table_headers.is_empty() || !table_rows.is_empty() {
                    blocks.push(PreviewBlock::Table {
                        headers: std::mem::take(&mut table_headers),
                        rows: std::mem::take(&mut table_rows),
                    });
                }
            }
            Event::Start(Tag::TableHead) => {
                in_table_head = true;
                current_row.clear();
            }
            Event::End(TagEnd::TableHead) => {
                in_table_head = false;
                table_headers = std::mem::take(&mut current_row);
            }
            Event::Start(Tag::TableRow) => {
                current_row.clear();
            }
            Event::End(TagEnd::TableRow) => {
                if !in_table_head && !current_row.is_empty() {
                    table_rows.push(std::mem::take(&mut current_row));
                }
            }
            Event::Start(Tag::TableCell) => {
                current_cell.clear();
            }
            Event::End(TagEnd::TableCell) => {
                current_row.push(current_cell.trim().to_string());
                current_cell.clear();
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                flush_inline(&mut span_buf, &mut blocks, in_blockquote);
                current_footnote = Some(label.to_string());
                footnote_buf.clear();
            }
            Event::End(TagEnd::FootnoteDefinition) => {
                if let Some(label) = current_footnote.take() {
                    blocks.push(PreviewBlock::FootnoteDef {
                        label,
                        text: footnote_buf.trim().to_string(),
                    });
                    footnote_buf.clear();
                }
            }
            Event::FootnoteReference(label) => {
                span_buf.push(InlineSpan::FootnoteRef(label.to_string()));
            }
            Event::Start(Tag::Heading { level, .. }) => {
                flush_inline(&mut span_buf, &mut blocks, in_blockquote);
                current_heading = Some(heading_num(level));
                text_buf.clear();
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(level) = current_heading.take() {
                    blocks.push(PreviewBlock::Heading {
                        level,
                        text: text_buf.trim().to_string(),
                    });
                    text_buf.clear();
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                flush_inline(&mut span_buf, &mut blocks, in_blockquote);
                in_code_block = true;
                code_lang = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase(),
                    CodeBlockKind::Indented => String::new(),
                };
                text_buf.clear();
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code_block = false;
                let text = text_buf.trim_end_matches('\n').to_string();
                let lang = std::mem::take(&mut code_lang);
                if lang == "mermaid" {
                    blocks.push(PreviewBlock::Mermaid { source: text });
                } else if lang == "math" || lang == "latex" {
                    blocks.push(PreviewBlock::MathBlock { expr: text });
                } else {
                    blocks.push(PreviewBlock::CodeBlock { lang, text });
                }
                text_buf.clear();
            }
            Event::Start(Tag::BlockQuote(_)) => {
                flush_inline(&mut span_buf, &mut blocks, false);
                in_blockquote = true;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                flush_inline(&mut span_buf, &mut blocks, true);
                in_blockquote = false;
            }
            Event::Start(Tag::List(start)) => {
                flush_inline(&mut span_buf, &mut blocks, in_blockquote);
                list_stack.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                list_stack.pop();
            }
            Event::Start(Tag::Item) => {
                in_item = true;
                item_task = None;
                span_buf.clear();
            }
            Event::End(TagEnd::Item) => {
                in_item = false;
                let spans = expand_wiki_links(std::mem::take(&mut span_buf));
                if let Some(checked) = item_task.take() {
                    let match_text = spans_to_plain(&spans).trim().to_string();
                    blocks.push(PreviewBlock::TaskItem {
                        checked,
                        match_text,
                        spans,
                    });
                } else if !spans.is_empty() {
                    let (ordered, index) = match list_stack.last_mut() {
                        Some(Some(num)) => {
                            let cur = *num as usize;
                            *num += 1;
                            (true, cur)
                        }
                        _ => (false, 0),
                    };
                    blocks.push(PreviewBlock::ListItem {
                        ordered,
                        index,
                        spans,
                    });
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if current_footnote.is_some() {
                    if !footnote_buf.is_empty() {
                        footnote_buf.push(' ');
                    }
                } else if !in_item && !in_table {
                    flush_inline(&mut span_buf, &mut blocks, in_blockquote);
                }
            }
            Event::Start(Tag::Strong) => bold = true,
            Event::End(TagEnd::Strong) => bold = false,
            Event::Start(Tag::Emphasis) => italic = true,
            Event::End(TagEnd::Emphasis) => italic = false,
            Event::Start(Tag::Strikethrough) => strike = true,
            Event::End(TagEnd::Strikethrough) => strike = false,
            Event::Rule => {
                flush_inline(&mut span_buf, &mut blocks, in_blockquote);
                blocks.push(PreviewBlock::Rule);
            }
            Event::TaskListMarker(checked) => {
                item_task = Some(checked);
            }
            Event::Code(code) => {
                if in_table {
                    current_cell.push_str(&code);
                } else if current_footnote.is_some() {
                    footnote_buf.push_str(&code);
                } else if current_heading.is_some() || in_code_block {
                    text_buf.push_str(&code);
                } else {
                    span_buf.push(InlineSpan::Code(code.to_string()));
                }
            }
            Event::Text(t) => {
                if in_table {
                    current_cell.push_str(&t);
                } else if current_footnote.is_some() {
                    footnote_buf.push_str(&t);
                } else if current_heading.is_some() || in_code_block {
                    text_buf.push_str(&t);
                } else if bold {
                    span_buf.push(InlineSpan::Bold(t.to_string()));
                } else if italic {
                    span_buf.push(InlineSpan::Italic(t.to_string()));
                } else if strike {
                    span_buf.push(InlineSpan::Strike(t.to_string()));
                } else {
                    span_buf.push(InlineSpan::Plain(t.to_string()));
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if in_table {
                    current_cell.push(' ');
                } else if current_footnote.is_some() {
                    footnote_buf.push(' ');
                } else if current_heading.is_some() || in_code_block {
                    text_buf.push(if in_code_block { '\n' } else { ' ' });
                } else if in_blockquote {
                    span_buf.push(InlineSpan::Plain("\n".to_string()));
                } else {
                    span_buf.push(InlineSpan::Plain(" ".to_string()));
                }
            }
            _ => {}
        }
    }

    if !span_buf.is_empty() {
        flush_inline(&mut span_buf, &mut blocks, in_blockquote);
    }

    blocks
}

/// Parse a standalone Obsidian embed line like `![[image.png|Alt]]` or `![[Note#Heading]]`.
fn parse_standalone_embed(text: &str) -> Option<(String, Option<String>, Option<String>)> {
    let trimmed = text.trim();
    let inner = trimmed.strip_prefix("![[")?.strip_suffix("]]")?;
    let (target_and_h, alias) = match inner.split_once('|') {
        Some((l, r)) => {
            let a = r.trim();
            (l.trim(), (!a.is_empty()).then(|| a.to_string()))
        }
        None => (inner.trim(), None),
    };
    let (target, heading) = match target_and_h.split_once('#') {
        Some((t, h)) => {
            let ht = h.trim();
            (t.trim().to_string(), (!ht.is_empty()).then(|| ht.to_string()))
        }
        None => (target_and_h.to_string(), None),
    };
    (!target.is_empty()).then_some((target, heading, alias))
}

/// Detect Obsidian-style callouts: `[!NOTE] Optional title\nBody...`
fn parse_callout(text: &str) -> Option<(String, String, String)> {
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix("[!")?;
    let end = rest.find(']')?;
    let kind = rest[..end].trim().to_ascii_uppercase();
    if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_alphabetic() || c == '-') {
        return None;
    }
    let after = &rest[end + 1..];
    let (title_line, body) = match after.split_once('\n') {
        Some((t, b)) => (t.trim(), b.trim()),
        None => (after.trim(), ""),
    };
    let title = if title_line.is_empty() {
        let mut chars = kind.to_ascii_lowercase().chars().collect::<Vec<_>>();
        if let Some(first) = chars.first_mut() {
            *first = first.to_ascii_uppercase();
        }
        chars.into_iter().collect()
    } else {
        title_line.to_string()
    };
    Some((kind, title, body.to_string()))
}

fn expand_wiki_links(raw: Vec<InlineSpan>) -> Vec<InlineSpan> {
    let mut merged: Vec<InlineSpan> = Vec::new();
    for span in raw {
        match (&mut merged.last_mut(), span) {
            (Some(InlineSpan::Plain(existing)), InlineSpan::Plain(more)) => {
                existing.push_str(&more);
            }
            (_, other) => merged.push(other),
        }
    }

    let mut out = Vec::new();
    for span in merged {
        match span {
            InlineSpan::Plain(text) => {
                let mut rest = text.as_str();
                while let Some(start) = rest.find("[[") {
                    if start > 0 {
                        out.push(InlineSpan::Plain(rest[..start].to_string()));
                    }
                    let after = &rest[start + 2..];
                    let Some(end) = after.find("]]") else {
                        out.push(InlineSpan::Plain(rest[start..].to_string()));
                        rest = "";
                        break;
                    };
                    let inside = &after[..end];
                    let (target_part, alias_part) = match inside.split_once('|') {
                        Some((t, a)) => (t.trim(), Some(a.trim())),
                        None => (inside.trim(), None),
                    };
                    let target = target_part
                        .split('#')
                        .next()
                        .unwrap_or(target_part)
                        .trim()
                        .to_string();
                    let label = alias_part
                        .filter(|a| !a.is_empty())
                        .map(ToString::to_string)
                        .unwrap_or_else(|| target.clone());
                    if !target.is_empty() {
                        out.push(InlineSpan::WikiLink { target, label });
                    }
                    rest = &after[end + 2..];
                }
                if !rest.is_empty() {
                    out.push(InlineSpan::Plain(rest.to_string()));
                }
            }
            other => out.push(other),
        }
    }
    out
}

pub fn spans_to_plain(spans: &[InlineSpan]) -> String {
    spans
        .iter()
        .map(|s| match s {
            InlineSpan::Plain(t)
            | InlineSpan::Bold(t)
            | InlineSpan::Italic(t)
            | InlineSpan::Code(t)
            | InlineSpan::Strike(t) => t.as_str(),
            InlineSpan::WikiLink { label, .. } => label.as_str(),
            InlineSpan::FootnoteRef(id) => id.as_str(),
        })
        .collect::<Vec<_>>()
        .join("")
}

fn heading_num(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_inline_spans_and_wikilinks() {
        let md = "# Title\n\nHello **bold** and *italic* and `code` and ~~gone~~ with [[Note A|Alias]].\n\n- [x] done\n";
        let blocks = parse_preview_blocks(md);
        assert!(matches!(&blocks[0], PreviewBlock::Heading { level: 1, text } if text == "Title"));
        let PreviewBlock::Paragraph { spans } = &blocks[1] else {
            panic!("expected paragraph");
        };
        assert!(spans.iter().any(|s| matches!(s, InlineSpan::Bold(t) if t == "bold")));
        assert!(spans.iter().any(|s| matches!(s, InlineSpan::Italic(t) if t == "italic")));
        assert!(spans.iter().any(|s| matches!(s, InlineSpan::Code(t) if t == "code")));
        assert!(spans.iter().any(|s| matches!(s, InlineSpan::Strike(t) if t == "gone")));
        assert!(spans
            .iter()
            .any(|s| matches!(s, InlineSpan::WikiLink { target, label } if target == "Note A" && label == "Alias")));
        assert!(matches!(&blocks[2], PreviewBlock::TaskItem { checked: true, .. }));
    }

    #[test]
    fn parses_tables_callouts_math_and_footnotes() {
        let md = r#"| A | B |
| - | - |
| 1 | 2 |

> [!WARNING] Heads up
> Be careful here.

$$E = mc^2$$

Text with note[^1].

[^1]: Footnote body.
"#;
        let blocks = parse_preview_blocks(md);
        assert!(blocks
            .iter()
            .any(|b| matches!(b, PreviewBlock::Table { headers, rows } if headers == &["A", "B"] && rows.len() == 1)));
        assert!(blocks
            .iter()
            .any(|b| matches!(b, PreviewBlock::Callout { kind, title, .. } if kind == "WARNING" && title == "Heads up")));
        assert!(blocks
            .iter()
            .any(|b| matches!(b, PreviewBlock::MathBlock { expr } if expr == "E = mc^2")));
        assert!(blocks
            .iter()
            .any(|b| matches!(b, PreviewBlock::FootnoteDef { label, text } if label == "1" && text == "Footnote body.")));
    }

    #[test]
    fn preserves_code_lang_and_detects_mermaid() {
        let md = "```rust\nfn main() {}\n```\n\n```mermaid\nflowchart LR\n  A[Start] --> B[End]\n```\n";
        let blocks = parse_preview_blocks(md);
        assert!(matches!(&blocks[0], PreviewBlock::CodeBlock { lang, .. } if lang == "rust"));
        assert!(matches!(&blocks[1], PreviewBlock::Mermaid { .. }));
    }

    #[test]
    fn parses_standalone_image_and_note_embeds_before_wikilinks() {
        let md = "![[attachments/image-1.png]]\n\n![[Other Note#Plan|See Plan]]\n";
        let blocks = parse_preview_blocks(md);
        assert!(matches!(
            &blocks[0],
            PreviewBlock::Embed { target, heading: None, alias: None }
            if target == "attachments/image-1.png"
        ));
        assert!(matches!(
            &blocks[1],
            PreviewBlock::Embed { target, heading: Some(h), alias: Some(a) }
            if target == "Other Note" && h == "Plan" && a == "See Plan"
        ));
    }
}
