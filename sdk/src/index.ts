export type Severity = "info" | "warning" | "error";

export interface Point {
  row: number;
  column: number;
}

export interface Span {
  startByte: number;
  endByte: number;
  start: Point;
  end: Point;
}

export interface Finding {
  ruleId: string;
  severity: Severity;
  message: string;
  filePath: string;
  span: Span;
}

export interface RuleMeta {
  id: string;
  description: string;
  languages?: string[];
}

export type SymbolKind = "function" | "method" | "type-def" | "variable" | "import-decl";
export type ChangeKind = "added" | "removed" | "modified" | "unchanged";

export interface CommentBlock {
  text: string;
  normalized: string;
  span: Span;
}

export interface QueryCapture {
  name: string;
  node: AstNode;
}

export interface QueryMatch {
  captures: QueryCapture[];
}

export interface AstNode {
  id(): bigint;
  kind(): string;
  isNamed(): boolean;
  text(): string;
  span(): Span;
  parent(): AstNode | undefined;
  children(): AstNode[];
  namedChildren(): AstNode[];
  childByField(name: string): AstNode | undefined;
  prevSibling(): AstNode | undefined;
  nextSibling(): AstNode | undefined;
  query(sexpr: string): QueryMatch[];
}

export interface SemanticSymbol {
  kind(): SymbolKind;
  name(): string;
  qualifiedName(): string;
  docComment(): CommentBlock | undefined;
  signatureNodes(): AstNode[];
  body(): AstNode | undefined;
  rawNode(): AstNode;
}

export interface SymbolDiff {
  kind: SymbolKind;
  change: ChangeKind;
  before?: SemanticSymbol;
  after?: SemanticSymbol;
  docChanged: boolean;
  signatureChanged: boolean;
  bodyChanged: boolean;
}

export interface FileDiff {
  path(): string;
  language(): string;
  beforeRoot(): AstNode | undefined;
  afterRoot(): AstNode | undefined;
  symbolDiffs(): SymbolDiff[];
}

const CALLABLE_KINDS: ReadonlySet<SymbolKind> = new Set(["function", "method"]);

/** Pure predicate: true when a symbol represents a function or method. */
export function isCallableSymbol(kind: SymbolKind): boolean {
  return CALLABLE_KINDS.has(kind);
}

/** Pure helper: filter symbol diffs to modified functions and methods. */
export function modifiedFunctions(file: FileDiff): SymbolDiff[] {
  return file
    .symbolDiffs()
    .filter((diff) => isCallableSymbol(diff.kind) && diff.change === "modified");
}

/** Pure helper: construct a Finding record. */
export function createFinding(
  ruleId: string,
  severity: Severity,
  filePath: string,
  span: Span,
  message: string,
): Finding {
  return { ruleId, severity, filePath, span, message };
}
