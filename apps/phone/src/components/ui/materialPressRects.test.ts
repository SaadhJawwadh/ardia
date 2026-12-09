import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const COMPONENTS_DIR = resolve(dirname(fileURLToPath(import.meta.url)), "..");

type Surface = { file: string; name: string; moving: string[]; caughtUp: string[] | null; holdsCorePresses: boolean };

const tsxFiles = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return tsxFiles(path);
    return entry.name.endsWith(".tsx") ? [path] : [];
  });

const sharedValuesRead = (node: ts.Node): Set<string> => {
  const read = new Set<string>();
  const visit = (child: ts.Node) => {
    if (ts.isPropertyAccessExpression(child) && child.name.text === "value" && ts.isIdentifier(child.expression)) read.add(child.expression.text);
    ts.forEachChild(child, visit);
  };
  visit(node);
  return read;
};

const setsTransform = (node: ts.Node): boolean => {
  let found = false;
  const visit = (child: ts.Node) => {
    if (found) return;
    if ((ts.isPropertyAssignment(child) || ts.isShorthandPropertyAssignment(child)) && child.name.getText() === "transform") found = true;
    else ts.forEachChild(child, visit);
  };
  visit(node);
  return found;
};

const calls = (body: ts.Node, callee: string): ts.CallExpression[] => {
  const found: ts.CallExpression[] = [];
  const visit = (child: ts.Node) => {
    if (ts.isCallExpression(child) && ts.isIdentifier(child.expression) && child.expression.text === callee) found.push(child);
    ts.forEachChild(child, visit);
  };
  visit(body);
  return found;
};

const localFunctions = (body: ts.Node): Map<string, ts.Node> => {
  const found = new Map<string, ts.Node>();
  const visit = (child: ts.Node) => {
    if (ts.isVariableDeclaration(child) && ts.isIdentifier(child.name) && child.initializer && (ts.isArrowFunction(child.initializer) || ts.isFunctionExpression(child.initializer))) found.set(child.name.text, child.initializer);
    ts.forEachChild(child, visit);
  };
  visit(body);
  return found;
};

const catchUpMotions = (body: ts.Node): ts.Expression[] => {
  const found: ts.Expression[] = [];
  const visit = (child: ts.Node) => {
    if ((ts.isJsxSelfClosingElement(child) || ts.isJsxOpeningElement(child)) && child.tagName.getText() === "FabricCatchUp") {
      for (const attribute of child.attributes.properties) {
        if (ts.isJsxAttribute(attribute) && attribute.name.getText() === "motion" && attribute.initializer && ts.isJsxExpression(attribute.initializer) && attribute.initializer.expression) found.push(attribute.initializer.expression);
      }
    }
    ts.forEachChild(child, visit);
  };
  visit(body);
  return found;
};

const corePressableNames = (source: ts.SourceFile): Set<string> => {
  const names = new Set<string>();
  for (const statement of source.statements) {
    if (!ts.isImportDeclaration(statement) || !ts.isStringLiteral(statement.moduleSpecifier) || statement.moduleSpecifier.text !== "react-native") continue;
    const bindings = statement.importClause?.namedBindings;
    if (bindings && ts.isNamedImports(bindings)) for (const element of bindings.elements) if ((element.propertyName ?? element.name).text === "Pressable") names.add(element.name.text);
  }
  return names;
};

const renders = (body: ts.Node, holds: (tag: string) => boolean): boolean => {
  let found = false;
  const visit = (child: ts.Node) => {
    if (found) return;
    if ((ts.isJsxSelfClosingElement(child) || ts.isJsxOpeningElement(child)) && holds(child.tagName.getText())) found = true;
    else if (ts.isJsxExpression(child) && child.expression && ts.isIdentifier(child.expression) && child.expression.text === "children") found = true;
    else ts.forEachChild(child, visit);
  };
  visit(body);
  return found;
};

const fileComponents = (source: ts.SourceFile): Map<string, ts.Node> => {
  const found = new Map<string, ts.Node>();
  for (const statement of source.statements) {
    if (ts.isFunctionDeclaration(statement) && statement.name && statement.body) found.set(statement.name.text, statement.body);
    if (!ts.isVariableStatement(statement)) continue;
    for (const declaration of statement.declarationList.declarations) {
      const value = declaration.initializer;
      if (ts.isIdentifier(declaration.name) && value && (ts.isArrowFunction(value) || ts.isFunctionExpression(value))) found.set(declaration.name.text, value.body);
    }
  }
  return found;
};

const componentsHoldingCorePresses = (source: ts.SourceFile, components: Map<string, ts.Node>): Set<string> => {
  const core = corePressableNames(source);
  const holding = new Set<string>();
  let grew = true;
  while (grew) {
    grew = false;
    for (const [name, body] of components) {
      if (holding.has(name) || !renders(body, (tag) => core.has(tag) || holding.has(tag))) continue;
      holding.add(name);
      grew = true;
    }
  }
  return holding;
};

function materialSurfaces(): Surface[] {
  return tsxFiles(COMPONENTS_DIR).flatMap((path) => {
    const source = ts.createSourceFile(path, readFileSync(path, "utf8"), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
    const components = fileComponents(source);
    const holding = componentsHoldingCorePresses(source, components);
    return [...components].flatMap(([name, body]): Surface[] => {
      if (!name.startsWith("Material")) return [];
      const moving = new Set<string>();
      for (const call of calls(body, "useAnimatedStyle")) {
        const factory = call.arguments[0];
        if (factory && setsTransform(factory)) for (const read of sharedValuesRead(factory)) moving.add(read);
      }
      if (moving.size === 0) return [];
      const functions = localFunctions(body);
      const motions = catchUpMotions(body);
      const caughtUp = motions.length === 0 ? null : [...new Set(motions.flatMap((motion) => [...sharedValuesRead(ts.isIdentifier(motion) ? functions.get(motion.text) ?? motion : motion)]))];
      return [{ file: relative(COMPONENTS_DIR, path), name, moving: [...moving].sort(), caughtUp, holdsCorePresses: holding.has(name) }];
    });
  });
}

const surfaces = materialSurfaces();

test("the scan sees which moving Material surfaces can hold a core Pressable: their own, or any child they are given", () => {
  const holding = surfaces.filter((surface) => surface.holdsCorePresses).map((surface) => surface.name).sort();
  const gestureOnly = surfaces.filter((surface) => !surface.holdsCorePresses).map((surface) => surface.name);
  for (const expected of ["MaterialBarHost", "MaterialDialog", "MaterialDialogCard", "MaterialMenu", "MaterialSheet"]) assert.ok(holding.includes(expected), `${expected} not found among ${holding.join(", ")}`);
  for (const expected of ["MaterialDeckBottomRow", "MaterialLibraryView"]) assert.ok(gestureOnly.includes(expected), `${expected} should only hold gesture-handler presses, found among ${gestureOnly.join(", ")}`);
});

test("every moving Material surface that can hold a core Pressable commits its settled motion to Fabric, so the press is not cancelled on the finger's first move", () => {
  const stale = surfaces
    .filter((surface) => surface.holdsCorePresses)
    .flatMap((surface) => {
      if (surface.caughtUp === null) return [`${surface.file} ${surface.name}: moves ${surface.moving.join(", ")} with no FabricCatchUp`];
      const missed = surface.moving.filter((read) => !surface.caughtUp!.includes(read));
      return missed.length ? [`${surface.file} ${surface.name}: FabricCatchUp misses ${missed.join(", ")}`] : [];
    });
  assert.deepEqual(stale, []);
});
