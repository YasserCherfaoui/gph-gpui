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
}

/// A parsed block for native GPUI Markdown preview rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewBlock {
    Heading { level: u8, text: String },
    Paragraph { spans: Vec<InlineSpan> },
    CodeBlock { lang: String, text: String },
    Mermaid { source: String },
    BlockQuote { text: String },
    ListItem {
        ordered: bool,
        index: usize,
        spans: Vec<InlineSpan>,
    },
    Rule,
}

/// Parse a Markdown document into renderable preview blocks with inline styling.
pub fn parse_preview_blocks(markdown: &str) -> Vec<PreviewBlock> {
    let mut blocks = Vec::new();
    let mut current_heading: Option<u8> = None;
    let mut in_code_block = false;
    let mut code_lang = String::new();
    let mut in_blockquote = false;
    let mut list_stack: Vec<Option<u64>> = Vec::new();
    let mut in_item = false;
    let mut bold = false;
    let mut italic = false;
    let mut strike = false;
    let mut text_buf = String::new();
    let mut span_buf: Vec<InlineSpan> = Vec::new();

    let flush_inline = |buf: &mut Vec<InlineSpan>, out: &mut Vec<PreviewBlock>, quoted: bool| {
        if buf.is_empty() {
            return;
        }
        let spans = expand_wiki_links(std::mem::take(buf));
        if quoted {
            let text = spans_to_plain(&spans);
            if !text.trim().is_empty() {
                out.push(PreviewBlock::BlockQuote { text });
            }
        } else {
            out.push(PreviewBlock::Paragraph { spans });
        }
    };

    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for event in Parser::new_ext(markdown, options) {
        match event {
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
                span_buf.clear();
            }
            Event::End(TagEnd::Item) => {
                in_item = false;
                let spans = expand_wiki_links(std::mem::take(&mut span_buf));
                if !spans.is_empty() {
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
                if !in_item {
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
                span_buf.push(InlineSpan::Plain(if checked {
                    "☑ ".to_string()
                } else {
                    "☐ ".to_string()
                }));
            }
            Event::Code(code) => {
                if current_heading.is_some() || in_code_block {
                    text_buf.push_str(&code);
                } else {
                    span_buf.push(InlineSpan::Code(code.to_string()));
                }
            }
            Event::Text(t) => {
                if current_heading.is_some() || in_code_block {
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
                if current_heading.is_some() || in_code_block {
                    text_buf.push(if in_code_block { '\n' } else { ' ' });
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

fn expand_wiki_links(raw: Vec<InlineSpan>) -> Vec<InlineSpan> {
    // Merge adjacent Plain spans so split `[[` / `]]` tokens from pulldown-cmark recombine.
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
        assert!(matches!(&blocks[2], PreviewBlock::ListItem { .. }));
    }

    #[test]
    fn preserves_code_lang_and_detects_mermaid() {
        let md = "```rust\nfn main() {}\n```\n\n```mermaid\nflowchart LR\n  A[Start] --> B[End]\n```\n";
        let blocks = parse_preview_blocks(md);
        assert!(matches!(&blocks[0], PreviewBlock::CodeBlock { lang, .. } if lang == "rust"));
        assert!(matches!(&blocks[1], PreviewBlock::Mermaid { .. }));
    }
}
