use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};

/// A parsed block for lightweight native GPUI Markdown preview rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewBlock {
    Heading { level: u8, text: String },
    Paragraph { text: String },
    CodeBlock { text: String },
    BlockQuote { text: String },
    ListItem { ordered: bool, index: usize, text: String },
    Rule,
}

/// Parse a Markdown document into renderable preview blocks using `pulldown-cmark`.
pub fn parse_preview_blocks(markdown: &str) -> Vec<PreviewBlock> {
    let mut blocks = Vec::new();
    let mut current_heading: Option<u8> = None;
    let mut in_code_block = false;
    let mut in_blockquote = false;
    let mut list_stack: Vec<Option<u64>> = Vec::new(); // None = bullet, Some(next) = ordered
    let mut in_item = false;
    let mut buf = String::new();

    let flush_paragraph = |b: &mut String, out: &mut Vec<PreviewBlock>, quoted: bool| {
        let trimmed = b.trim();
        if !trimmed.is_empty() {
            if quoted {
                out.push(PreviewBlock::BlockQuote {
                    text: trimmed.to_string(),
                });
            } else {
                out.push(PreviewBlock::Paragraph {
                    text: trimmed.to_string(),
                });
            }
        }
        b.clear();
    };

    for event in Parser::new(markdown) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                flush_paragraph(&mut buf, &mut blocks, in_blockquote);
                current_heading = Some(heading_num(level));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(level) = current_heading.take() {
                    blocks.push(PreviewBlock::Heading {
                        level,
                        text: buf.trim().to_string(),
                    });
                    buf.clear();
                }
            }
            Event::Start(Tag::CodeBlock(_)) => {
                flush_paragraph(&mut buf, &mut blocks, in_blockquote);
                in_code_block = true;
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code_block = false;
                blocks.push(PreviewBlock::CodeBlock {
                    text: buf.trim_end_matches('\n').to_string(),
                });
                buf.clear();
            }
            Event::Start(Tag::BlockQuote(_)) => {
                flush_paragraph(&mut buf, &mut blocks, false);
                in_blockquote = true;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                flush_paragraph(&mut buf, &mut blocks, true);
                in_blockquote = false;
            }
            Event::Start(Tag::List(start)) => {
                flush_paragraph(&mut buf, &mut blocks, in_blockquote);
                list_stack.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                list_stack.pop();
            }
            Event::Start(Tag::Item) => {
                in_item = true;
                buf.clear();
            }
            Event::End(TagEnd::Item) => {
                in_item = false;
                let trimmed = buf.trim().to_string();
                buf.clear();
                if !trimmed.is_empty() {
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
                        text: trimmed,
                    });
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if !in_item {
                    flush_paragraph(&mut buf, &mut blocks, in_blockquote);
                }
            }
            Event::Rule => {
                flush_paragraph(&mut buf, &mut blocks, in_blockquote);
                blocks.push(PreviewBlock::Rule);
            }
            Event::Text(t) | Event::Code(t) => buf.push_str(&t),
            Event::SoftBreak | Event::HardBreak => {
                if in_code_block {
                    buf.push('\n');
                } else {
                    buf.push(' ');
                }
            }
            _ => {}
        }
    }

    if !buf.trim().is_empty() {
        flush_paragraph(&mut buf, &mut blocks, in_blockquote);
    }

    blocks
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

/// Extract `[[target]]` targets inside a preview block string for clickable links.
pub fn extract_wiki_targets(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            break;
        };
        let inside = &after[..end];
        let target = inside
            .split('|')
            .next()
            .unwrap_or(inside)
            .split('#')
            .next()
            .unwrap_or(inside)
            .trim();
        if !target.is_empty() {
            out.push(target.to_string());
        }
        rest = &after[end + 2..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_lists_quotes_and_code() {
        let md = "# Title\n\nParagraph with [[Note A|Alias]].\n\n- one\n- two\n\n> quoted\n\n```\nlet x = 1;\n```\n---\n";
        let blocks = parse_preview_blocks(md);
        assert!(matches!(&blocks[0], PreviewBlock::Heading { level: 1, text } if text == "Title"));
        assert!(blocks.iter().any(|b| matches!(b, PreviewBlock::ListItem { ordered: false, .. })));
        assert!(blocks.iter().any(|b| matches!(b, PreviewBlock::BlockQuote { .. })));
        assert!(blocks.iter().any(|b| matches!(b, PreviewBlock::CodeBlock { text } if text == "let x = 1;")));
        assert!(blocks.iter().any(|b| matches!(b, PreviewBlock::Rule)));

        assert_eq!(extract_wiki_targets("See [[Note A|Alias]] and [[B#Sec]]"), vec!["Note A", "B"]);
    }
}
