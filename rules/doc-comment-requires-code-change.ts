import {
  createFinding,
  modifiedFunctions,
  type FileDiff,
  type Finding,
  type RuleMeta,
  type SymbolDiff,
} from "../sdk/src/index.ts";

const RULE_ID = "doc-comment-requires-code-change";
const RULE_DESCRIPTION =
  "Disallows modifying a function's doc comment when the underlying function code did not change.";

export function meta(): RuleMeta {
  return {
    id: RULE_ID,
    description: RULE_DESCRIPTION,
    languages: undefined,
  };
}

function isDocOnlyChange(diff: SymbolDiff): boolean {
  return diff.docChanged && !diff.signatureChanged && !diff.bodyChanged;
}

function toFinding(filePath: string, diff: SymbolDiff): Finding | null {
  const after = diff.after;
  if (!after) {
    return null;
  }

  const doc = after.docComment();
  const span = doc ? doc.span : after.rawNode().span();
  const message = `Doc comment for '${after.qualifiedName()}' was modified, but its underlying code did not change.`;

  return createFinding(RULE_ID, "warning", filePath, span, message);
}

export function check(file: FileDiff): Finding[] {
  const filePath = file.path();
  return modifiedFunctions(file)
    .filter(isDocOnlyChange)
    .map((diff) => toFinding(filePath, diff))
    .filter((finding): finding is Finding => finding !== null);
}
