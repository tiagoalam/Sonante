import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import ts from 'typescript';

function imports(path, scriptKind = ts.ScriptKind.TSX) {
  const source = readFileSync(new URL(path, import.meta.url), 'utf8');
  const file = ts.createSourceFile(path, source, ts.ScriptTarget.Latest, true, scriptKind);
  const staticImports = [];
  const dynamicImports = [];
  const visit = node => {
    if (ts.isImportDeclaration(node) && ts.isStringLiteral(node.moduleSpecifier)) {
      staticImports.push(node.moduleSpecifier.text);
    }
    if (ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword
      && node.arguments[0] && ts.isStringLiteral(node.arguments[0])) {
      dynamicImports.push(node.arguments[0].text);
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  return { staticImports, dynamicImports };
}

test('personal collection artwork does not pull the deferred Navidrome view into the entry graph', () => {
  assert.ok(imports('../src/App.tsx').staticImports.includes('./components/PersonalCollectionsView'));
  assert.ok(imports('../src/components/PersonalCollectionsView.tsx').staticImports.includes('./PersonalCollectionArtwork'));
  const artwork = imports('../src/components/PersonalCollectionArtwork.tsx');
  assert.ok(artwork.staticImports.includes('./NavidromeArtwork'));
  assert.ok(!artwork.staticImports.includes('./NavidromeView'));
  assert.ok(!imports('../src/components/NavidromeArtwork.tsx').staticImports.includes('./NavidromeView'));
  assert.ok(imports('../src/components/deferredViews.tsx').dynamicImports.includes('./NavidromeView'));
});
