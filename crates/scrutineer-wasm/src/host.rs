use std::sync::Arc;

use scrutineer_core::{
    ChangeKind as CoreChangeKind, CommentBlock as CoreCommentBlock, ExtractedSymbol, FileDiffData,
    Finding as CoreFinding, NodeRef, ParsedTree, Point as CorePoint, RuleMeta as CoreRuleMeta,
    Severity as CoreSeverity, Span as CoreSpan, SymbolKind as CoreSymbolKind, run_query,
    structural_equals,
};
use wasmtime::component::{Linker, Resource, ResourceTable};
use wasmtime::{Config, Engine, Store};

use crate::compiler::CompiledRule;
use crate::error::WasmError;

wasmtime::component::bindgen!({
    path: "../../wit/scrutineer.wit",
    world: "rule-world",
    with: {
        "scrutineer:core/ast.node": HostNode,
        "scrutineer:core/semantic.symbol": HostSymbol,
        "scrutineer:core/diff.file-diff": HostFileDiff,
    },
});

use scrutineer::core::ast::{self as wit_ast, QueryCapture, QueryMatch};
use scrutineer::core::diff as wit_diff;
use scrutineer::core::semantic as wit_semantic;
use scrutineer::core::types as wit_types;

pub struct HostNode {
    parsed: Arc<ParsedTree>,
    node_ref: NodeRef,
}

pub struct HostSymbol {
    parsed: Arc<ParsedTree>,
    symbol: ExtractedSymbol,
}

pub struct HostFileDiff {
    data: Arc<FileDiffData>,
}

struct HostState {
    table: ResourceTable,
}

impl HostState {
    fn new() -> Self {
        Self {
            table: ResourceTable::new(),
        }
    }

    fn push_node(&mut self, parsed: Arc<ParsedTree>, node_ref: NodeRef) -> Resource<HostNode> {
        self.table
            .push(HostNode { parsed, node_ref })
            .expect("resource table push node")
    }

    fn push_symbol(
        &mut self,
        parsed: Arc<ParsedTree>,
        symbol: ExtractedSymbol,
    ) -> Resource<HostSymbol> {
        self.table
            .push(HostSymbol { parsed, symbol })
            .expect("resource table push symbol")
    }
}

fn to_wit_span(span: CoreSpan) -> wit_types::Span {
    wit_types::Span {
        start_byte: span.start_byte,
        end_byte: span.end_byte,
        start: wit_types::Point {
            row: span.start.row,
            column: span.start.column,
        },
        end: wit_types::Point {
            row: span.end.row,
            column: span.end.column,
        },
    }
}

fn from_wit_span(span: wit_types::Span) -> CoreSpan {
    CoreSpan {
        start_byte: span.start_byte,
        end_byte: span.end_byte,
        start: CorePoint {
            row: span.start.row,
            column: span.start.column,
        },
        end: CorePoint {
            row: span.end.row,
            column: span.end.column,
        },
    }
}

fn from_wit_severity(sev: wit_types::Severity) -> CoreSeverity {
    match sev {
        wit_types::Severity::Info => CoreSeverity::Info,
        wit_types::Severity::Warning => CoreSeverity::Warning,
        wit_types::Severity::Error => CoreSeverity::Error,
    }
}

fn from_wit_finding(f: wit_types::Finding) -> CoreFinding {
    CoreFinding {
        rule_id: f.rule_id,
        severity: from_wit_severity(f.severity),
        message: f.message,
        file_path: f.file_path,
        span: from_wit_span(f.span),
    }
}

fn from_wit_meta(m: wit_types::RuleMeta) -> CoreRuleMeta {
    CoreRuleMeta {
        id: m.id,
        description: m.description,
        languages: m.languages,
    }
}

fn to_wit_symbol_kind(k: CoreSymbolKind) -> wit_semantic::SymbolKind {
    match k {
        CoreSymbolKind::Function => wit_semantic::SymbolKind::Function,
        CoreSymbolKind::Method => wit_semantic::SymbolKind::Method,
        CoreSymbolKind::TypeDef => wit_semantic::SymbolKind::TypeDef,
        CoreSymbolKind::Variable => wit_semantic::SymbolKind::Variable,
        CoreSymbolKind::ImportDecl => wit_semantic::SymbolKind::ImportDecl,
    }
}

fn to_wit_change_kind(c: CoreChangeKind) -> wit_semantic::ChangeKind {
    match c {
        CoreChangeKind::Added => wit_semantic::ChangeKind::Added,
        CoreChangeKind::Removed => wit_semantic::ChangeKind::Removed,
        CoreChangeKind::Modified => wit_semantic::ChangeKind::Modified,
        CoreChangeKind::Unchanged => wit_semantic::ChangeKind::Unchanged,
    }
}

fn to_wit_comment(c: &CoreCommentBlock) -> wit_semantic::CommentBlock {
    wit_semantic::CommentBlock {
        text: c.text.clone(),
        normalized: c.normalized.clone(),
        span: to_wit_span(c.span),
    }
}

impl wit_types::Host for HostState {}

impl wit_ast::Host for HostState {
    fn structural_equals(
        &mut self,
        a: Resource<HostNode>,
        b: Resource<HostNode>,
        ignore_comments: bool,
    ) -> bool {
        let a_entry = self.table.get(&a).expect("valid node a");
        let b_entry = self.table.get(&b).expect("valid node b");
        match (
            a_entry.node_ref.resolve(&a_entry.parsed),
            b_entry.node_ref.resolve(&b_entry.parsed),
        ) {
            (Some(a_node), Some(b_node)) => structural_equals(
                a_node,
                &a_entry.parsed,
                b_node,
                &b_entry.parsed,
                ignore_comments,
            ),
            _ => false,
        }
    }
}

impl wit_ast::HostNode for HostState {
    fn id(&mut self, self_: Resource<HostNode>) -> u64 {
        let entry = self.table.get(&self_).expect("valid node");
        entry
            .node_ref
            .resolve(&entry.parsed)
            .map(|n| n.id() as u64)
            .unwrap_or(0)
    }

    fn kind(&mut self, self_: Resource<HostNode>) -> String {
        let entry = self.table.get(&self_).expect("valid node");
        entry.node_ref.kind.clone()
    }

    fn is_named(&mut self, self_: Resource<HostNode>) -> bool {
        let entry = self.table.get(&self_).expect("valid node");
        entry
            .node_ref
            .resolve(&entry.parsed)
            .is_some_and(|n| n.is_named())
    }

    fn text(&mut self, self_: Resource<HostNode>) -> String {
        let entry = self.table.get(&self_).expect("valid node");
        entry
            .node_ref
            .resolve(&entry.parsed)
            .map(|n| entry.parsed.node_text(n).to_string())
            .unwrap_or_default()
    }

    fn span(&mut self, self_: Resource<HostNode>) -> wit_types::Span {
        let entry = self.table.get(&self_).expect("valid node");
        let span = entry
            .node_ref
            .resolve(&entry.parsed)
            .map(CoreSpan::from_node)
            .unwrap_or(CoreSpan {
                start_byte: entry.node_ref.start_byte as u32,
                end_byte: entry.node_ref.end_byte as u32,
                start: CorePoint { row: 0, column: 0 },
                end: CorePoint { row: 0, column: 0 },
            });
        to_wit_span(span)
    }

    fn parent(&mut self, self_: Resource<HostNode>) -> Option<Resource<HostNode>> {
        let (parsed, parent_ref) = {
            let entry = self.table.get(&self_).expect("valid node");
            let parent = entry
                .node_ref
                .resolve(&entry.parsed)
                .and_then(|n| n.parent())
                .map(NodeRef::from_node);
            (Arc::clone(&entry.parsed), parent)
        };
        parent_ref.map(|r| self.push_node(parsed, r))
    }

    fn children(&mut self, self_: Resource<HostNode>) -> Vec<Resource<HostNode>> {
        let (parsed, child_refs) = {
            let entry = self.table.get(&self_).expect("valid node");
            let refs: Vec<_> = entry
                .node_ref
                .resolve(&entry.parsed)
                .map(|n| {
                    let mut cursor = n.walk();
                    n.children(&mut cursor).map(NodeRef::from_node).collect()
                })
                .unwrap_or_default();
            (Arc::clone(&entry.parsed), refs)
        };
        child_refs
            .into_iter()
            .map(|r| self.push_node(Arc::clone(&parsed), r))
            .collect()
    }

    fn named_children(&mut self, self_: Resource<HostNode>) -> Vec<Resource<HostNode>> {
        let (parsed, child_refs) = {
            let entry = self.table.get(&self_).expect("valid node");
            let refs: Vec<_> = entry
                .node_ref
                .resolve(&entry.parsed)
                .map(|n| {
                    let mut cursor = n.walk();
                    n.named_children(&mut cursor)
                        .map(NodeRef::from_node)
                        .collect()
                })
                .unwrap_or_default();
            (Arc::clone(&entry.parsed), refs)
        };
        child_refs
            .into_iter()
            .map(|r| self.push_node(Arc::clone(&parsed), r))
            .collect()
    }

    fn child_by_field(
        &mut self,
        self_: Resource<HostNode>,
        name: String,
    ) -> Option<Resource<HostNode>> {
        let (parsed, child_ref) = {
            let entry = self.table.get(&self_).expect("valid node");
            let child = entry
                .node_ref
                .resolve(&entry.parsed)
                .and_then(|n| n.child_by_field_name(&name))
                .map(NodeRef::from_node);
            (Arc::clone(&entry.parsed), child)
        };
        child_ref.map(|r| self.push_node(parsed, r))
    }

    fn prev_sibling(&mut self, self_: Resource<HostNode>) -> Option<Resource<HostNode>> {
        let (parsed, sib_ref) = {
            let entry = self.table.get(&self_).expect("valid node");
            let sib = entry
                .node_ref
                .resolve(&entry.parsed)
                .and_then(|n| n.prev_sibling())
                .map(NodeRef::from_node);
            (Arc::clone(&entry.parsed), sib)
        };
        sib_ref.map(|r| self.push_node(parsed, r))
    }

    fn next_sibling(&mut self, self_: Resource<HostNode>) -> Option<Resource<HostNode>> {
        let (parsed, sib_ref) = {
            let entry = self.table.get(&self_).expect("valid node");
            let sib = entry
                .node_ref
                .resolve(&entry.parsed)
                .and_then(|n| n.next_sibling())
                .map(NodeRef::from_node);
            (Arc::clone(&entry.parsed), sib)
        };
        sib_ref.map(|r| self.push_node(parsed, r))
    }

    fn query(
        &mut self,
        self_: Resource<HostNode>,
        sexpr: String,
    ) -> Result<Vec<QueryMatch>, String> {
        let (parsed, matches) = {
            let entry = self.table.get(&self_).expect("valid node");
            let Some(root) = entry.node_ref.resolve(&entry.parsed) else {
                return Ok(Vec::new());
            };
            let matches = run_query(&entry.parsed, root, &sexpr).map_err(|e| e.to_string())?;
            (Arc::clone(&entry.parsed), matches)
        };

        Ok(matches
            .into_iter()
            .map(|m| QueryMatch {
                captures: m
                    .captures
                    .into_iter()
                    .map(|c| QueryCapture {
                        name: c.name,
                        node: self.push_node(Arc::clone(&parsed), c.node),
                    })
                    .collect(),
            })
            .collect())
    }

    fn drop(&mut self, rep: Resource<HostNode>) -> wasmtime::Result<()> {
        self.table.delete(rep)?;
        Ok(())
    }
}

impl wit_semantic::Host for HostState {}

impl wit_semantic::HostSymbol for HostState {
    fn kind(&mut self, self_: Resource<HostSymbol>) -> wit_semantic::SymbolKind {
        let entry = self.table.get(&self_).expect("valid symbol");
        to_wit_symbol_kind(entry.symbol.kind)
    }

    fn name(&mut self, self_: Resource<HostSymbol>) -> String {
        let entry = self.table.get(&self_).expect("valid symbol");
        entry.symbol.name.clone()
    }

    fn qualified_name(&mut self, self_: Resource<HostSymbol>) -> String {
        let entry = self.table.get(&self_).expect("valid symbol");
        entry.symbol.qualified_name.clone()
    }

    fn doc_comment(&mut self, self_: Resource<HostSymbol>) -> Option<wit_semantic::CommentBlock> {
        let entry = self.table.get(&self_).expect("valid symbol");
        entry.symbol.doc_comment.as_ref().map(to_wit_comment)
    }

    fn signature_nodes(&mut self, self_: Resource<HostSymbol>) -> Vec<Resource<HostNode>> {
        let (parsed, sig_refs) = {
            let entry = self.table.get(&self_).expect("valid symbol");
            (
                Arc::clone(&entry.parsed),
                entry.symbol.signature_nodes.clone(),
            )
        };
        sig_refs
            .into_iter()
            .map(|r| self.push_node(Arc::clone(&parsed), r))
            .collect()
    }

    fn body(&mut self, self_: Resource<HostSymbol>) -> Option<Resource<HostNode>> {
        let (parsed, body_ref) = {
            let entry = self.table.get(&self_).expect("valid symbol");
            (Arc::clone(&entry.parsed), entry.symbol.body_node.clone())
        };
        body_ref.map(|r| self.push_node(parsed, r))
    }

    fn raw_node(&mut self, self_: Resource<HostSymbol>) -> Resource<HostNode> {
        let (parsed, node_ref) = {
            let entry = self.table.get(&self_).expect("valid symbol");
            (Arc::clone(&entry.parsed), entry.symbol.node.clone())
        };
        self.push_node(parsed, node_ref)
    }

    fn drop(&mut self, rep: Resource<HostSymbol>) -> wasmtime::Result<()> {
        self.table.delete(rep)?;
        Ok(())
    }
}

impl wit_diff::Host for HostState {}

impl wit_diff::HostFileDiff for HostState {
    fn path(&mut self, self_: Resource<HostFileDiff>) -> String {
        let entry = self.table.get(&self_).expect("valid file diff");
        entry.data.path.clone()
    }

    fn language(&mut self, self_: Resource<HostFileDiff>) -> String {
        let entry = self.table.get(&self_).expect("valid file diff");
        entry.data.language.as_str().to_string()
    }

    fn before_root(&mut self, self_: Resource<HostFileDiff>) -> Option<Resource<HostNode>> {
        let before = {
            let entry = self.table.get(&self_).expect("valid file diff");
            entry.data.before.clone().map(Arc::new)
        };
        before.map(|parsed| {
            let root_ref = NodeRef::from_node(parsed.root_node());
            self.push_node(parsed, root_ref)
        })
    }

    fn after_root(&mut self, self_: Resource<HostFileDiff>) -> Option<Resource<HostNode>> {
        let after = {
            let entry = self.table.get(&self_).expect("valid file diff");
            entry.data.after.clone().map(Arc::new)
        };
        after.map(|parsed| {
            let root_ref = NodeRef::from_node(parsed.root_node());
            self.push_node(parsed, root_ref)
        })
    }

    fn symbol_diffs(&mut self, self_: Resource<HostFileDiff>) -> Vec<wit_semantic::SymbolDiff> {
        let data = {
            let entry = self.table.get(&self_).expect("valid file diff");
            Arc::clone(&entry.data)
        };

        let before_tree = data.before.clone().map(Arc::new);
        let after_tree = data.after.clone().map(Arc::new);

        data.symbol_diffs
            .iter()
            .map(|sd| {
                let before_sym = sd.before.as_ref().and_then(|sym| {
                    before_tree
                        .as_ref()
                        .map(|tree| self.push_symbol(Arc::clone(tree), sym.clone()))
                });
                let after_sym = sd.after.as_ref().and_then(|sym| {
                    after_tree
                        .as_ref()
                        .map(|tree| self.push_symbol(Arc::clone(tree), sym.clone()))
                });
                wit_semantic::SymbolDiff {
                    kind: to_wit_symbol_kind(sd.kind),
                    change: to_wit_change_kind(sd.change),
                    before: before_sym,
                    after: after_sym,
                    doc_changed: sd.doc_changed,
                    signature_changed: sd.signature_changed,
                    body_changed: sd.body_changed,
                }
            })
            .collect()
    }

    fn drop(&mut self, rep: Resource<HostFileDiff>) -> wasmtime::Result<()> {
        self.table.delete(rep)?;
        Ok(())
    }
}

pub struct RuleEngine {
    engine: Engine,
    linker: Linker<HostState>,
}

impl RuleEngine {
    pub fn new() -> Result<Self, WasmError> {
        let mut config = Config::new();
        config.wasm_component_model(true);
        let engine = Engine::new(&config)?;
        let mut linker = Linker::new(&engine);
        RuleWorld::add_to_linker::<_, wasmtime::component::HasSelf<_>>(&mut linker, |state| state)?;
        Ok(Self { engine, linker })
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn rule_meta(&self, rule: &CompiledRule) -> Result<CoreRuleMeta, WasmError> {
        let mut store = Store::new(&self.engine, HostState::new());
        let instance = RuleWorld::instantiate(&mut store, &rule.component, &self.linker)?;
        let meta = instance.call_meta(&mut store)?;
        Ok(from_wit_meta(meta))
    }

    pub fn run_rule(
        &self,
        rule: &CompiledRule,
        file_diff: Arc<FileDiffData>,
    ) -> Result<Vec<CoreFinding>, WasmError> {
        let mut store = Store::new(&self.engine, HostState::new());
        let instance = RuleWorld::instantiate(&mut store, &rule.component, &self.linker)?;
        let meta = instance.call_meta(&mut store)?;

        if let Some(ref allowed_langs) = meta.languages {
            let lang = file_diff.language.as_str();
            if !allowed_langs.iter().any(|l| l.eq_ignore_ascii_case(lang)) {
                return Ok(Vec::new());
            }
        }

        let diff_handle = store
            .data_mut()
            .table
            .push(HostFileDiff { data: file_diff })
            .expect("push file diff");
        let wit_findings = instance.call_check(&mut store, diff_handle)?;
        Ok(wit_findings.into_iter().map(from_wit_finding).collect())
    }
}
