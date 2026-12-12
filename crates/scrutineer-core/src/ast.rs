use std::sync::Arc;

use streaming_iterator::StreamingIterator;
use tree_sitter::{Node, Parser, Query, QueryCursor, Tree};

use crate::error::CoreError;
use crate::language::LanguageId;

#[derive(Debug, Clone)]
pub struct ParsedTree {
    pub source: Arc<String>,
    pub tree: Arc<Tree>,
    pub language: LanguageId,
}

impl ParsedTree {
    pub fn parse(source: String, language: LanguageId) -> Result<Self, CoreError> {
        let profile = language.profile();
        let mut parser = Parser::new();
        parser
            .set_language(&profile.ts_language)
            .map_err(|e| CoreError::LanguageSetup(e.to_string()))?;
        let tree = parser
            .parse(source.as_str(), None)
            .ok_or(CoreError::ParseFailed)?;
        Ok(Self {
            source: Arc::new(source),
            tree: Arc::new(tree),
            language,
        })
    }

    pub fn root_node(&self) -> Node<'_> {
        self.tree.root_node()
    }

    pub fn node_text<'a>(&'a self, node: Node<'_>) -> &'a str {
        node.utf8_text(self.source.as_bytes()).unwrap_or("")
    }

    /// Resolve a node by its byte range and kind within this tree.
    pub fn find_node(&self, start_byte: usize, end_byte: usize, kind: &str) -> Option<Node<'_>> {
        let mut current = self
            .root_node()
            .descendant_for_byte_range(start_byte, end_byte)?;
        loop {
            if current.start_byte() == start_byte
                && current.end_byte() == end_byte
                && current.kind() == kind
            {
                return Some(current);
            }
            current = current.parent()?;
        }
    }
}

#[derive(Debug, Clone)]
pub struct NodeRef {
    pub start_byte: usize,
    pub end_byte: usize,
    pub kind: String,
}

impl NodeRef {
    pub fn from_node(node: Node<'_>) -> Self {
        Self {
            start_byte: node.start_byte(),
            end_byte: node.end_byte(),
            kind: node.kind().to_string(),
        }
    }

    pub fn resolve<'a>(&self, parsed: &'a ParsedTree) -> Option<Node<'a>> {
        parsed.find_node(self.start_byte, self.end_byte, &self.kind)
    }
}

#[derive(Debug, Clone)]
pub struct QueryCaptureData {
    pub name: String,
    pub node: NodeRef,
}

#[derive(Debug, Clone)]
pub struct QueryMatchData {
    pub captures: Vec<QueryCaptureData>,
}

pub fn run_query(
    parsed: &ParsedTree,
    root: Node<'_>,
    sexpr: &str,
) -> Result<Vec<QueryMatchData>, CoreError> {
    let profile = parsed.language.profile();
    let query =
        Query::new(&profile.ts_language, sexpr).map_err(|e| CoreError::InvalidQuery(e.message))?;
    let capture_names = query.capture_names();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&query, root, parsed.source.as_bytes());
    let mut results = Vec::new();
    while let Some(m) = matches.next() {
        let captures = m
            .captures
            .iter()
            .map(|c| QueryCaptureData {
                name: capture_names[c.index as usize].to_string(),
                node: NodeRef::from_node(c.node),
            })
            .collect();
        results.push(QueryMatchData { captures });
    }
    Ok(results)
}

fn is_comment(node: Node<'_>, comment_kinds: &[&str]) -> bool {
    comment_kinds.contains(&node.kind())
}

fn is_skipped(
    node: Node<'_>,
    comment_kinds: &[&str],
    ignore_comments: bool,
    excluded_range: Option<(usize, usize)>,
) -> bool {
    if ignore_comments && is_comment(node, comment_kinds) {
        return true;
    }
    if let Some((start, end)) = excluded_range
        && node.start_byte() == start
        && node.end_byte() == end
    {
        return true;
    }
    false
}

/// Pure structural equality between two AST subtrees, optionally ignoring comments
/// and an optional excluded child byte range (such as a Python docstring node).
pub fn structural_equals(
    a: Node<'_>,
    a_parsed: &ParsedTree,
    b: Node<'_>,
    b_parsed: &ParsedTree,
    ignore_comments: bool,
) -> bool {
    structural_equals_excluding(a, a_parsed, None, b, b_parsed, None, ignore_comments)
}

pub fn structural_equals_excluding(
    a: Node<'_>,
    a_parsed: &ParsedTree,
    a_exclude: Option<(usize, usize)>,
    b: Node<'_>,
    b_parsed: &ParsedTree,
    b_exclude: Option<(usize, usize)>,
    ignore_comments: bool,
) -> bool {
    if a.kind() != b.kind() {
        return false;
    }

    let a_comments = a_parsed.language.profile().comment_kinds;
    let b_comments = b_parsed.language.profile().comment_kinds;

    let mut a_cursor = a.walk();
    let a_children: Vec<Node<'_>> = a
        .children(&mut a_cursor)
        .filter(|child| !is_skipped(*child, a_comments, ignore_comments, a_exclude))
        .collect();

    let mut b_cursor = b.walk();
    let b_children: Vec<Node<'_>> = b
        .children(&mut b_cursor)
        .filter(|child| !is_skipped(*child, b_comments, ignore_comments, b_exclude))
        .collect();

    if a_children.len() != b_children.len() {
        return false;
    }

    if a_children.is_empty() {
        return a_parsed.node_text(a) == b_parsed.node_text(b);
    }

    a_children.into_iter().zip(b_children).all(|(ac, bc)| {
        structural_equals_excluding(
            ac,
            a_parsed,
            a_exclude,
            bc,
            b_parsed,
            b_exclude,
            ignore_comments,
        )
    })
}
