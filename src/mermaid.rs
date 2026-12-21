use std::collections::BTreeMap;

/// Direction of a Mermaid `flowchart` / `graph` diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowDir {
    Horizontal, // LR / RL
    Vertical,   // TD / TB / BT
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowEdge {
    pub from: String,
    pub from_label: String,
    pub to: String,
    pub to_label: String,
    pub edge_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MermaidDiagram {
    pub dir: FlowDir,
    pub edges: Vec<FlowEdge>,
    pub standalone_nodes: Vec<String>,
}

/// Parse a subset of Mermaid syntax (`flowchart` / `graph` `TD|TB|LR|RL`) for
/// pure-Rust native GPUI rendering. Returns `None` for unsupported diagram types
/// so callers can render a clean styled source fallback.
pub fn parse_flowchart(source: &str) -> Option<MermaidDiagram> {
    let mut lines = source
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("%%"));
    let header = lines.next()?;
    let lower = header.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("flowchart")
        .or_else(|| lower.strip_prefix("graph"))?
        .trim();
    let dir = match rest {
        "lr" | "rl" => FlowDir::Horizontal,
        "td" | "tb" | "bt" | "" => FlowDir::Vertical,
        _ => return None,
    };

    let mut labels: BTreeMap<String, String> = BTreeMap::new();
    let mut edges = Vec::new();
    let mut standalone = Vec::new();

    for line in lines {
        if let Some((lhs, rhs)) = split_edge(line) {
            let (edge_label, to_raw) = extract_edge_label(rhs);
            let (from_id, from_lbl) = parse_node_token(lhs, &mut labels);
            let (to_id, to_lbl) = parse_node_token(to_raw, &mut labels);
            if !from_id.is_empty() && !to_id.is_empty() {
                edges.push(FlowEdge {
                    from: from_id,
                    from_label: from_lbl,
                    to: to_id,
                    to_label: to_lbl,
                    edge_label,
                });
            }
        } else {
            let (id, lbl) = parse_node_token(line, &mut labels);
            if !id.is_empty() && !labels.is_empty() {
                standalone.push(lbl);
            }
        }
    }

    if edges.is_empty() && standalone.is_empty() {
        return None;
    }

    let standalone_nodes = if edges.is_empty() {
        standalone
    } else {
        Vec::new()
    };

    Some(MermaidDiagram {
        dir,
        edges,
        standalone_nodes,
    })
}

fn split_edge(line: &str) -> Option<(&str, &str)> {
    for arrow in ["-->", "---", "-.->", "==>", "->"] {
        if let Some((lhs, rhs)) = line.split_once(arrow) {
            return Some((lhs.trim(), rhs.trim()));
        }
    }
    None
}

fn extract_edge_label(rhs: &str) -> (Option<String>, &str) {
    if let Some(after) = rhs.strip_prefix('|') {
        if let Some((lbl, rest)) = after.split_once('|') {
            let clean = lbl.trim();
            return (
                if clean.is_empty() {
                    None
                } else {
                    Some(clean.to_string())
                },
                rest.trim(),
            );
        }
    }
    (None, rhs.trim())
}

fn parse_node_token(raw: &str, labels: &mut BTreeMap<String, String>) -> (String, String) {
    let trimmed = raw.trim().trim_end_matches(';');
    for (open, close) in [("[", "]"), ("(", ")"), ("{", "}"), ("([", "])")] {
        if let Some((id_part, rest)) = trimmed.split_once(open) {
            let id = id_part.trim();
            if let Some(inner) = rest.strip_suffix(close) {
                let lbl = inner
                    .trim()
                    .trim_matches('"')
                    .to_string();
                let final_lbl = if lbl.is_empty() {
                    id.to_string()
                } else {
                    lbl
                };
                if !id.is_empty() {
                    labels.insert(id.to_string(), final_lbl.clone());
                    return (id.to_string(), final_lbl);
                }
            }
        }
    }
    let id = trimmed.to_string();
    let lbl = labels.get(&id).cloned().unwrap_or_else(|| id.clone());
    (id, lbl)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flowchart_with_labels_and_edges() {
        let src = r#"
            flowchart LR
            A[User Input] -->|parse| B{Valid?}
            B -->|yes| C(Save Note)
        "#;
        let diagram = parse_flowchart(src).expect("should parse flowchart");
        assert_eq!(diagram.dir, FlowDir::Horizontal);
        assert_eq!(diagram.edges.len(), 2);
        assert_eq!(diagram.edges[0].from_label, "User Input");
        assert_eq!(diagram.edges[0].edge_label.as_deref(), Some("parse"));
        assert_eq!(diagram.edges[0].to_label, "Valid?");
        assert_eq!(diagram.edges[1].from_label, "Valid?");
        assert_eq!(diagram.edges[1].to_label, "Save Note");
    }

    #[test]
    fn returns_none_for_unsupported_sequence_diagram() {
        let src = "sequenceDiagram\n  Alice->>Bob: Hi\n";
        assert!(parse_flowchart(src).is_none());
    }
}
