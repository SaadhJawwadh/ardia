import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const BROWSING_DIR = dirname(fileURLToPath(import.meta.url));
const HOST_PILL_PATH = resolve(BROWSING_DIR, "HostPill.tsx");

type ElementNode = { type: unknown; props: Record<string, unknown> };

function createReactStub() {
  const Fragment = Symbol("Fragment");
  const createElement = (type: unknown, props: Record<string, unknown> | null, ...children: unknown[]): ElementNode => ({
    type,
    props: {
      ...(props ?? {}),
      ...(children.length === 0 ? {} : { children: children.length === 1 ? children[0] : children }),
    },
  });
  return {
    Fragment,
    createElement,
    createContext: <T,>(value: T) => ({ current: value, Provider: Symbol("Provider") }),
    useContext: <T,>(ctx: { current: T }) => ctx.current,
    useState: <T,>(initial: T | (() => T)) => [typeof initial === "function" ? (initial as () => T)() : initial, () => undefined],
    useMemo: <T,>(factory: () => T) => factory(),
    useCallback: <T,>(fn: T) => fn,
    useRef: <T,>(current: T) => ({ current }),
    useEffect: () => undefined,
    useLayoutEffect: () => undefined,
  };
}

function loadTsx(filePath: string, mocks: Record<string, unknown>): Record<string, unknown> {
  const source = readFileSync(filePath, "utf8");
  const transpiled = ts.transpileModule(source, {
    fileName: filePath,
    compilerOptions: { jsx: ts.JsxEmit.React, module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true },
  }).outputText;
  const fallbackRequire = createRequire(filePath);
  const exportsObj: Record<string, unknown> = {};
  const moduleObj = { exports: exportsObj };
  const customRequire = (specifier: string): unknown => (specifier in mocks ? mocks[specifier] : fallbackRequire(specifier));
  const fn = new Function("exports", "require", "module", "__filename", "__dirname", "React", transpiled);
  fn(exportsObj, customRequire, moduleObj, filePath, dirname(filePath), mocks.react);
  return moduleObj.exports as Record<string, unknown>;
}

function findElements(node: unknown, predicate: (el: ElementNode) => boolean): ElementNode[] {
  const found: ElementNode[] = [];
  const visit = (cur: unknown) => {
    if (Array.isArray(cur)) {
      for (const item of cur) visit(item);
      return;
    }
    if (typeof cur !== "object" || cur === null || !("type" in cur) || !("props" in cur)) return;
    const el = cur as ElementNode;
    if (predicate(el)) found.push(el);
    visit(el.props.children);
  };
  visit(node);
  return found;
}

function flattenStyle(style: unknown): Record<string, unknown> {
  if (!style) return {};
  if (Array.isArray(style)) return Object.assign({}, ...style.map(flattenStyle));
  if (typeof style === "object") return { ...(style as Record<string, unknown>) };
  return {};
}

test("HostPill constrains AddressMenuTrigger, button, and host text inside the pill bounds", () => {
  const react = createReactStub();
  const Pressable = Symbol("Pressable");
  const Text = Symbol("Text");
  const View = Symbol("View");
  const AddressMenuTrigger = Symbol("AddressMenuTrigger");
  const PlateInk = Symbol("PlateInk");
  const ChromeSurface = Symbol("ChromeSurface");

  const mod = loadTsx(HOST_PILL_PATH, {
    react,
    "react-native": {
      Platform: { OS: "android" },
      Pressable,
      Text,
      StyleSheet: { create: <T,>(s: T) => s, absoluteFill: {} },
    },
    "react-native-reanimated": {
      __esModule: true,
      default: { View },
      runOnJS: (fn: unknown) => fn,
      useAnimatedReaction: () => undefined,
      useAnimatedStyle: () => ({}),
      useSharedValue: <T,>(v: T) => ({ value: v }),
      withSpring: (v: unknown) => v,
      withTiming: (v: unknown) => v,
    },
    "../../platform/lab": { isLabBuild: false },
    "../../state/app/haptics": { haptics: { barPress: () => undefined } },
    "../../state/app/launchFlags": { launchArguments: () => ({ pillHold: false }) },
    "../../state/page/hooks": { usePageBusy: () => false },
    "../ui": {
      capsule: (h: number) => h / 2,
      chromeLayout: { barCastsShadow: true },
      ChromeSurface,
      controlSize: { hitTarget: 44 },
      Favicon: Symbol("Favicon"),
      floatingBarLayout: { addressSpacing: 6, maxTextScale: 1.3, control: 44 },
      LoadWash: Symbol("LoadWash"),
      motionAliases: { hostPillEase: (t: number) => t },
      PlateInk,
      pressedLook: () => ({}),
      screenReaderActions: (actions: unknown[]) => ({ accessibilityActions: actions }),
      slopToReach: () => ({ left: 0, right: 0, top: 0, bottom: 0 }),
      Symbol: Symbol("Symbol"),
      tabsMotion: { barCollapse: {}, barCollapseReduced: 0 },
      useReduceMotion: () => false,
      useTheme: () => ({ rowPressed: "#eee" }),
      useWashTint: () => "#000",
    },
    "../ui/IncognitoSpecs": { privateMark: "eyes" },
    "./addressMenu": { AddressMenuTrigger },
    "./FloatingBar": {
      barAddress: (tab: { id: string; url: string; isPrivate: boolean }) => ({
        tabId: tab.id,
        host: tab.url,
        pageUrl: tab.url,
        iconUrl: null,
        isPrivate: tab.isPrivate,
        insecure: false,
      }),
      spokenAddress: (a: { host: string }) => a.host,
    },
    "./hostPillTokens": {
      hostPillLayout: {
        glassMs: 120,
        height: 30,
        maxWidth: 240,
        sideInset: 12,
        spacing: 6,
        siteIcon: 13,
        hostText: 13.5,
        hostWeight: "500",
        privateSymbolShare: 28 / 16,
        maxTextScale: 1.3,
        collapsedScale: 0.62,
      },
    },
    "./NotSecureLock": { NotSecureLock: Symbol("NotSecureLock") },
    "./DownloadIndicator": { DownloadIndicator: Symbol("DownloadIndicator") },
    "./barReturn": {
      useBarReturn: () => ({
        centreGlass: { shown: true, shownMs: 0 },
        centreShown: true,
        centreGlyphs: {},
        ids: null,
      }),
    },
    "../../state/media/store": { notePillWidth: () => undefined },
  });

  const HostPill = mod.HostPill as (props: Record<string, unknown>) => unknown;
  const longUrl = `data:text/html;base64,${"A".repeat(200)}+`;
  const tree = HostPill({
    tab: { id: "t1", url: longUrl, isPrivate: false },
    dark: false,
    shown: true,
    contentStyle: {},
    onExpand: () => undefined,
  });

  const content = findElements(tree, (el) => el.props.testID === "hostPillContent")[0]!;
  const contentStyle = flattenStyle(content.props.style);
  assert.equal(contentStyle.overflow, "hidden");
  assert.equal(contentStyle.borderRadius, 15);

  const trigger = findElements(tree, (el) => el.type === AddressMenuTrigger)[0]!;
  const triggerStyle = flattenStyle(trigger.props.style);
  assert.equal(triggerStyle.flexShrink, 1);
  assert.equal(triggerStyle.minWidth, 0);

  const buttonTree = (trigger.props.children as (h: Record<string, unknown>) => unknown)({
    onLongPress: () => undefined,
    screenReaderActions: [],
  });
  const button = findElements(buttonTree, (el) => el.type === Pressable)[0]!;
  const buttonStyle = flattenStyle(button.props.style);
  assert.equal(buttonStyle.flexShrink, 1);
  assert.equal(buttonStyle.minWidth, 0);

  const plateInk = findElements(button, (el) => el.type === PlateInk)[0]!;
  const inner = (plateInk.props.children as (arg: Record<string, unknown>) => unknown)({
    chrome: { foreground: "#000", secondary: "#666", notSecure: "#c00" },
  });
  const hostText = findElements(inner, (el) => el.type === Text)[0]!;
  const hostStyle = flattenStyle(hostText.props.style);
  assert.equal(hostText.props.numberOfLines, 1);
  assert.equal(hostText.props.ellipsizeMode, "middle");
  assert.equal(hostStyle.flexShrink, 1);
  assert.equal(hostStyle.minWidth, 0);
});
