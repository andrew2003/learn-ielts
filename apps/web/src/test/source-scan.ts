import ts from "typescript";

const TEXT_ATTRIBUTES = new Set(["aria-label", "title", "placeholder", "alt", "label"]);
const LETTERS = /\p{L}/u;
const COLOUR_LITERAL = /#[0-9a-fA-F]{3,8}\b|\brgba?\(|\bhsla?\(/;

export interface Finding {
  line: number;
  text: string;
}

/** JSX text and string attributes that carry letters: those must come from the translation files. */
export function findHardCodedText(source: string, fileName = "file.tsx"): Finding[] {
  const file = ts.createSourceFile(
    fileName,
    source,
    ts.ScriptTarget.Latest,
    true,
    ts.ScriptKind.TSX,
  );
  const findings: Finding[] = [];
  const report = (node: ts.Node, text: string) => {
    findings.push({ line: file.getLineAndCharacterOfPosition(node.getStart()).line + 1, text });
  };
  const visit = (node: ts.Node) => {
    if (ts.isJsxText(node)) {
      const text = node.getText().trim();
      if (LETTERS.test(text)) {
        report(node, text);
      }
    }
    if (ts.isJsxAttribute(node) && TEXT_ATTRIBUTES.has(node.name.getText())) {
      const initializer = node.initializer;
      if (
        initializer !== undefined &&
        ts.isStringLiteral(initializer) &&
        LETTERS.test(initializer.text)
      ) {
        report(node, `${node.name.getText()}="${initializer.text}"`);
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  return findings;
}

export function findColourLiterals(source: string): string[] {
  return source
    .split("\n")
    .filter((line) => COLOUR_LITERAL.test(line))
    .map((line) => line.trim());
}
