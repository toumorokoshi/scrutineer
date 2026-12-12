use std::collections::{HashMap, HashSet};

use streaming_iterator::StreamingIterator;
use tree_sitter::{Node, Query, QueryCursor};

use crate::ast::{NodeRef, ParsedTree, structural_equals, structural_equals_excluding};
use crate::error::CoreError;
use crate::language::{DocStyle, LanguageId, LanguageProfile};
use crate::types::{ChangeKind, CommentBlock, Point, Span, SymbolKind};

const MAX_DOC_COMMENT_LINE_GAP: usize = 1;

#[derive(Debug, Clone)]
pub struct ExtractedSymbol {
    pub kind: SymbolKind,
    pub name: String,
    pub qualified_name: String,
    pub doc_comment: Option<CommentBlock>,
    pub node: NodeRef,
    pub signature_nodes: Vec<NodeRef>,
    pub body_node: Option<NodeRef>,
    /// Byte range of an in-body docstring (e.g. Python) to exclude from body code comparisons.
    pub body_docstring_range: Option<(usize, usize)>,
}

#[derive(Debug, Clone)]
pub struct SymbolDiffData {
    pub kind: SymbolKind,
    pub change: ChangeKind,
    pub before: Option<ExtractedSymbol>,
    pub after: Option<ExtractedSymbol>,
    pub doc_changed: bool,
    pub signature_changed: bool,
    pub body_changed: bool,
}

#[derive(Debug, Clone)]
pub struct FileDiffData {
    pub path: String,
    pub language: LanguageId,
    pub before: Option<ParsedTree>,
    pub after: Option<ParsedTree>,
    pub symbol_diffs: Vec<SymbolDiffData>,
}

/// Normalize comment text by stripping common comment delimiters and surrounding whitespace
/// per line while preserving the semantic prose.
pub fn normalize_comment(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped_delims = trimmed
        .strip_prefix("/**")
        .or_else(|| trimmed.strip_prefix("/*"))
        .and_then(|s| s.strip_suffix("*/"))
        .or_else(|| {
            trimmed
                .strip_prefix("\"\"\"")
                .and_then(|s| s.strip_suffix("\"\"\""))
        })
        .or_else(|| {
            trimmed
                .strip_prefix("'''")
                .and_then(|s| s.strip_suffix("'''"))
        })
        .unwrap_or(trimmed);

    stripped_delims
        .lines()
        .map(|line| {
            let l = line.trim();
            let l = l
                .strip_prefix("///")
                .or_else(|| l.strip_prefix("//!"))
                .or_else(|| l.strip_prefix("//"))
                .or_else(|| l.strip_prefix('#'))
                .or_else(|| l.strip_prefix('*'))
                .unwrap_or(l);
            l.trim()
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn find_leading_doc_comment(
    node: Node<'_>,
    parsed: &ParsedTree,
    profile: &LanguageProfile,
) -> Option<CommentBlock> {
    let mut anchor = node;
    while let Some(parent) = anchor.parent() {
        if profile.wrapper_kinds.contains(&parent.kind()) {
            anchor = parent;
        } else {
            break;
        }
    }

    let mut comment_nodes: Vec<Node<'_>> = Vec::new();
    let mut anchor_start_row = anchor.start_position().row;
    let mut cursor = anchor.prev_sibling();

    while let Some(sib) = cursor {
        let sib_end_row = sib.end_position().row;
        if anchor_start_row.saturating_sub(sib_end_row) > MAX_DOC_COMMENT_LINE_GAP {
            break;
        }
        if profile.comment_kinds.contains(&sib.kind()) {
            comment_nodes.push(sib);
            anchor_start_row = sib.start_position().row;
        } else if profile.skip_sibling_kinds.contains(&sib.kind()) {
            anchor_start_row = sib.start_position().row;
        } else {
            break;
        }
        cursor = sib.prev_sibling();
    }

    if comment_nodes.is_empty() {
        return None;
    }

    comment_nodes.reverse();
    let first = comment_nodes[0];
    let last = *comment_nodes.last().expect("non-empty");
    let raw_text = comment_nodes
        .iter()
        .map(|n| parsed.node_text(*n))
        .collect::<Vec<_>>()
        .join("\n");

    let start = first.start_position();
    let end = last.end_position();

    Some(CommentBlock {
        normalized: normalize_comment(&raw_text),
        text: raw_text,
        span: Span {
            start_byte: first.start_byte() as u32,
            end_byte: last.end_byte() as u32,
            start: Point {
                row: start.row as u32,
                column: start.column as u32,
            },
            end: Point {
                row: end.row as u32,
                column: end.column as u32,
            },
        },
    })
}

fn find_python_docstring(
    body: Node<'_>,
    parsed: &ParsedTree,
) -> Option<(CommentBlock, (usize, usize))> {
    let mut cursor = body.walk();
    let first_stmt = body.named_children(&mut cursor).next()?;
    if first_stmt.kind() != "expression_statement" {
        return None;
    }
    let mut stmt_cursor = first_stmt.walk();
    let mut exprs = first_stmt.named_children(&mut stmt_cursor);
    let string_node = exprs.next()?;
    if string_node.kind() != "string" || exprs.next().is_some() {
        return None;
    }
    let raw_text = parsed.node_text(string_node).to_string();
    let comment = CommentBlock {
        normalized: normalize_comment(&raw_text),
        text: raw_text,
        span: Span::from_node(string_node),
    };
    Some((comment, (first_stmt.start_byte(), first_stmt.end_byte())))
}

fn compute_qualified_name(
    node: Node<'_>,
    name: &str,
    parsed: &ParsedTree,
    profile: &LanguageProfile,
) -> String {
    let mut parts = vec![name.to_string()];
    let mut current = node.parent();
    while let Some(parent) = current {
        if profile.container_kinds.contains(&parent.kind())
            && let Some(container_name) = parent
                .child_by_field_name("name")
                .or_else(|| parent.child_by_field_name("type"))
                .map(|n| parsed.node_text(n).trim().to_string())
                .filter(|s| !s.is_empty())
        {
            parts.push(container_name);
        }
        current = parent.parent();
    }
    parts.reverse();
    parts.join("::")
}

fn is_method_in_container(node: Node<'_>, profile: &LanguageProfile) -> bool {
    let mut current = node.parent();
    while let Some(parent) = current {
        if profile.container_kinds.contains(&parent.kind()) {
            return true;
        }
        current = parent.parent();
    }
    false
}

pub fn extract_symbols(parsed: &ParsedTree) -> Result<Vec<ExtractedSymbol>, CoreError> {
    let profile = parsed.language.profile();
    let query = Query::new(&profile.ts_language, profile.symbols_query)
        .map_err(|e| CoreError::InvalidQuery(e.message))?;
    let capture_names = query.capture_names();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&query, parsed.root_node(), parsed.source.as_bytes());

    let mut symbols = Vec::new();
    let mut seen_nodes: HashSet<(usize, usize)> = HashSet::new();

    while let Some(m) = matches.next() {
        let mut kind: Option<SymbolKind> = None;
        let mut sym_node: Option<Node<'_>> = None;
        let mut name_node: Option<Node<'_>> = None;
        let mut sig_nodes: Vec<Node<'_>> = Vec::new();
        let mut body_node: Option<Node<'_>> = None;

        for capture in m.captures {
            match capture_names[capture.index as usize] {
                "symbol.function" => {
                    kind = Some(if is_method_in_container(capture.node, &profile) {
                        SymbolKind::Method
                    } else {
                        SymbolKind::Function
                    });
                    sym_node = Some(capture.node);
                }
                "symbol.method" => {
                    kind = Some(SymbolKind::Method);
                    sym_node = Some(capture.node);
                }
                "symbol.type_def" => {
                    kind = Some(SymbolKind::TypeDef);
                    sym_node = Some(capture.node);
                }
                "symbol.variable" => {
                    kind = Some(SymbolKind::Variable);
                    sym_node = Some(capture.node);
                }
                "symbol.import_decl" => {
                    kind = Some(SymbolKind::ImportDecl);
                    sym_node = Some(capture.node);
                }
                "symbol.name" => name_node = Some(capture.node),
                "symbol.params" | "symbol.return_type" => sig_nodes.push(capture.node),
                "symbol.body" => body_node = Some(capture.node),
                _ => {}
            }
        }

        let (Some(kind), Some(sym_node)) = (kind, sym_node) else {
            continue;
        };

        if !seen_nodes.insert((sym_node.start_byte(), sym_node.end_byte())) {
            continue;
        }

        let name = name_node
            .map(|n| parsed.node_text(n).to_string())
            .unwrap_or_else(|| parsed.node_text(sym_node).trim().to_string());
        let qualified_name = compute_qualified_name(sym_node, &name, parsed, &profile);

        let (doc_comment, body_docstring_range) = match profile.doc_style {
            DocStyle::LeadingSiblings => {
                (find_leading_doc_comment(sym_node, parsed, &profile), None)
            }
            DocStyle::FirstBodyString => {
                match body_node.and_then(|b| find_python_docstring(b, parsed)) {
                    Some((doc, range)) => (Some(doc), Some(range)),
                    None => (find_leading_doc_comment(sym_node, parsed, &profile), None),
                }
            }
        };

        symbols.push(ExtractedSymbol {
            kind,
            name,
            qualified_name,
            doc_comment,
            node: NodeRef::from_node(sym_node),
            signature_nodes: sig_nodes.into_iter().map(NodeRef::from_node).collect(),
            body_node: body_node.map(NodeRef::from_node),
            body_docstring_range,
        });
    }

    Ok(symbols)
}

fn compare_signature(
    before: &ExtractedSymbol,
    before_tree: &ParsedTree,
    after: &ExtractedSymbol,
    after_tree: &ParsedTree,
) -> bool {
    if before.signature_nodes.len() != after.signature_nodes.len() {
        return true;
    }
    before
        .signature_nodes
        .iter()
        .zip(after.signature_nodes.iter())
        .any(
            |(b_ref, a_ref)| match (b_ref.resolve(before_tree), a_ref.resolve(after_tree)) {
                (Some(b_node), Some(a_node)) => {
                    !structural_equals(b_node, before_tree, a_node, after_tree, true)
                }
                _ => true,
            },
        )
}

fn compare_body(
    before: &ExtractedSymbol,
    before_tree: &ParsedTree,
    after: &ExtractedSymbol,
    after_tree: &ParsedTree,
) -> bool {
    match (&before.body_node, &after.body_node) {
        (None, None) => false,
        (Some(b_ref), Some(a_ref)) => match (b_ref.resolve(before_tree), a_ref.resolve(after_tree))
        {
            (Some(b_node), Some(a_node)) => !structural_equals_excluding(
                b_node,
                before_tree,
                before.body_docstring_range,
                a_node,
                after_tree,
                after.body_docstring_range,
                true,
            ),
            _ => true,
        },
        _ => true,
    }
}

type SymbolKey = (SymbolKind, String, usize);

fn index_symbols(symbols: Vec<ExtractedSymbol>) -> Vec<(SymbolKey, ExtractedSymbol)> {
    let mut counts: HashMap<(SymbolKind, String), usize> = HashMap::new();
    symbols
        .into_iter()
        .map(|sym| {
            let counter = counts
                .entry((sym.kind, sym.qualified_name.clone()))
                .or_insert(0);
            let idx = *counter;
            *counter += 1;
            ((sym.kind, sym.qualified_name.clone(), idx), sym)
        })
        .collect()
}

pub fn compute_file_diff(
    path: String,
    language: LanguageId,
    before_src: Option<String>,
    after_src: Option<String>,
) -> Result<FileDiffData, CoreError> {
    let before = before_src
        .map(|src| ParsedTree::parse(src, language))
        .transpose()?;
    let after = after_src
        .map(|src| ParsedTree::parse(src, language))
        .transpose()?;

    let before_syms = before
        .as_ref()
        .map(extract_symbols)
        .transpose()?
        .unwrap_or_default();
    let after_syms = after
        .as_ref()
        .map(extract_symbols)
        .transpose()?
        .unwrap_or_default();

    let mut before_map: HashMap<SymbolKey, ExtractedSymbol> =
        index_symbols(before_syms).into_iter().collect();
    let after_indexed = index_symbols(after_syms);

    let mut symbol_diffs = Vec::new();

    for (key, after_sym) in after_indexed {
        if let Some(before_sym) = before_map.remove(&key) {
            let before_tree = before.as_ref().expect("before tree present");
            let after_tree = after.as_ref().expect("after tree present");

            let doc_changed = before_sym.doc_comment.as_ref().map(|c| &c.normalized)
                != after_sym.doc_comment.as_ref().map(|c| &c.normalized);
            let signature_changed =
                compare_signature(&before_sym, before_tree, &after_sym, after_tree);
            let body_changed = compare_body(&before_sym, before_tree, &after_sym, after_tree);
            let change = if doc_changed || signature_changed || body_changed {
                ChangeKind::Modified
            } else {
                ChangeKind::Unchanged
            };

            symbol_diffs.push(SymbolDiffData {
                kind: after_sym.kind,
                change,
                before: Some(before_sym),
                after: Some(after_sym),
                doc_changed,
                signature_changed,
                body_changed,
            });
        } else {
            symbol_diffs.push(SymbolDiffData {
                kind: after_sym.kind,
                change: ChangeKind::Added,
                before: None,
                after: Some(after_sym),
                doc_changed: false,
                signature_changed: false,
                body_changed: false,
            });
        }
    }

    for (_, before_sym) in before_map {
        symbol_diffs.push(SymbolDiffData {
            kind: before_sym.kind,
            change: ChangeKind::Removed,
            before: Some(before_sym),
            after: None,
            doc_changed: false,
            signature_changed: false,
            body_changed: false,
        });
    }

    Ok(FileDiffData {
        path,
        language,
        before,
        after,
        symbol_diffs,
    })
}
