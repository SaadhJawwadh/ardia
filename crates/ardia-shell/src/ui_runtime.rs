use std::fmt::Write as _;

use crate::host_module::json_string;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluentParam {
    None,
    Length,
    Color,
    Number,
    Count,
    Raw(&'static str),
}

#[derive(Clone, Copy, Debug)]
pub struct FluentMethod {
    pub name: &'static str,
    pub template: &'static str,
    pub param: FluentParam,
}

const fn flag(name: &'static str, template: &'static str) -> FluentMethod {
    FluentMethod {
        name,
        template,
        param: FluentParam::None,
    }
}

const fn length(name: &'static str, template: &'static str) -> FluentMethod {
    FluentMethod {
        name,
        template,
        param: FluentParam::Length,
    }
}

const fn color(name: &'static str, template: &'static str) -> FluentMethod {
    FluentMethod {
        name,
        template,
        param: FluentParam::Color,
    }
}

const fn number(name: &'static str, template: &'static str) -> FluentMethod {
    FluentMethod {
        name,
        template,
        param: FluentParam::Number,
    }
}

const fn count(name: &'static str, template: &'static str) -> FluentMethod {
    FluentMethod {
        name,
        template,
        param: FluentParam::Count,
    }
}

const fn raw(name: &'static str, template: &'static str, ts: &'static str) -> FluentMethod {
    FluentMethod {
        name,
        template,
        param: FluentParam::Raw(ts),
    }
}

pub const FLUENT_METHODS: &[FluentMethod] = &[
    flag("flex", "flex"),
    flag("block", "block"),
    flag("hidden", "hidden"),
    flag("visible", "visible"),
    flag("invisible", "invisible"),
    flag("flex_row", "flex-row"),
    flag("flex_col", "flex-col"),
    flag("flex_row_reverse", "flex-row-reverse"),
    flag("flex_col_reverse", "flex-col-reverse"),
    flag("flex_wrap", "flex-wrap"),
    flag("flex_nowrap", "flex-nowrap"),
    flag("flex_1", "flex-1"),
    flag("flex_auto", "flex-auto"),
    flag("flex_initial", "flex-initial"),
    flag("flex_none", "flex-none"),
    flag("flex_grow", "grow"),
    flag("flex_shrink", "shrink"),
    flag("flex_shrink_0", "shrink-0"),
    flag("items_start", "items-start"),
    flag("items_center", "items-center"),
    flag("items_end", "items-end"),
    flag("items_baseline", "items-baseline"),
    flag("items_stretch", "items-stretch"),
    flag("justify_start", "justify-start"),
    flag("justify_center", "justify-center"),
    flag("justify_end", "justify-end"),
    flag("justify_between", "justify-between"),
    flag("justify_around", "justify-around"),
    flag("justify_evenly", "justify-evenly"),
    flag("self_start", "self-start"),
    flag("self_center", "self-center"),
    flag("self_end", "self-end"),
    flag("self_stretch", "self-stretch"),
    flag("content_start", "content-start"),
    flag("content_center", "content-center"),
    flag("content_end", "content-end"),
    flag("content_between", "content-between"),
    flag("relative", "relative"),
    flag("absolute", "absolute"),
    flag("overflow_hidden", "overflow-hidden"),
    flag("overflow_x_hidden", "overflow-x-hidden"),
    flag("overflow_y_hidden", "overflow-y-hidden"),
    flag("overflow_scroll", "overflow-scroll"),
    flag("overflow_x_scroll", "overflow-x-scroll"),
    flag("overflow_y_scroll", "overflow-y-scroll"),
    flag("size_full", "size-full"),
    flag("w_full", "w-full"),
    flag("h_full", "h-full"),
    flag("w_auto", "w-auto"),
    flag("h_auto", "h-auto"),
    flag("truncate", "truncate"),
    flag("text_ellipsis", "text-ellipsis"),
    flag("whitespace_nowrap", "whitespace-nowrap"),
    flag("whitespace_normal", "whitespace-normal"),
    flag("text_left", "text-left"),
    flag("text_center", "text-center"),
    flag("text_right", "text-right"),
    flag("text_xs", "text-xs"),
    flag("text_sm", "text-sm"),
    flag("text_base", "text-base"),
    flag("text_lg", "text-lg"),
    flag("text_xl", "text-xl"),
    flag("text_2xl", "text-2xl"),
    flag("italic", "italic"),
    flag("not_italic", "not-italic"),
    flag("underline", "underline"),
    flag("line_through", "line-through"),
    flag("font_light", "font-light"),
    flag("font_normal", "font-normal"),
    flag("font_medium", "font-medium"),
    flag("font_semibold", "font-semibold"),
    flag("font_bold", "font-bold"),
    flag("cursor_pointer", "cursor-pointer"),
    flag("cursor_default", "cursor-default"),
    flag("cursor_text", "cursor-text"),
    flag("cursor_grab", "cursor-grab"),
    flag("border_dashed", "border-dashed"),
    flag("border_solid", "border-solid"),
    flag("rounded_none", "rounded-none"),
    flag("rounded_sm", "rounded-sm"),
    flag("rounded_md", "rounded-md"),
    flag("rounded_lg", "rounded-lg"),
    flag("rounded_xl", "rounded-xl"),
    flag("rounded_full", "rounded-full"),
    flag("shadow_none", "shadow-none"),
    flag("shadow_sm", "shadow-sm"),
    flag("shadow_md", "shadow-md"),
    flag("shadow_lg", "shadow-lg"),
    flag("shadow_xl", "shadow-xl"),
    length("gap", "gap-$"),
    length("gap_x", "gap-x-$"),
    length("gap_y", "gap-y-$"),
    length("p", "p-$"),
    length("px", "px-$"),
    length("py", "py-$"),
    length("pt", "pt-$"),
    length("pr", "pr-$"),
    length("pb", "pb-$"),
    length("pl", "pl-$"),
    length("m", "m-$"),
    length("mx", "mx-$"),
    length("my", "my-$"),
    length("mt", "mt-$"),
    length("mr", "mr-$"),
    length("mb", "mb-$"),
    length("ml", "ml-$"),
    length("w", "w-$"),
    length("h", "h-$"),
    length("size", "size-$"),
    length("min_w", "min-w-$"),
    length("min_h", "min-h-$"),
    length("max_w", "max-w-$"),
    length("max_h", "max-h-$"),
    length("basis", "basis-$"),
    length("inset", "inset-$"),
    length("top", "top-$"),
    length("right", "right-$"),
    length("bottom", "bottom-$"),
    length("left", "left-$"),
    length("rounded", "rounded-$"),
    length("rounded_t", "rounded-t-$"),
    length("rounded_b", "rounded-b-$"),
    length("rounded_l", "rounded-l-$"),
    length("rounded_r", "rounded-r-$"),
    length("rounded_tl", "rounded-tl-$"),
    length("rounded_tr", "rounded-tr-$"),
    length("rounded_bl", "rounded-bl-$"),
    length("rounded_br", "rounded-br-$"),
    length("border", "border-$"),
    length("border_t", "border-t-$"),
    length("border_r", "border-r-$"),
    length("border_b", "border-b-$"),
    length("border_l", "border-l-$"),
    length("text_size", "text-$"),
    length("leading", "leading-$"),
    color("bg", "bg-$"),
    color("text_color", "text-$"),
    color("border_color", "border-$"),
    number("opacity", "opacity-$"),
    number("font_weight", "font-$"),
    count("line_clamp", "line-clamp-$"),
    number("aspect_ratio", "aspect-$"),
    raw(
        "cursor",
        "cursor-$",
        "\"default\" | \"pointer\" | \"text\" | \"move\" | \"grab\" | \"grabbing\" | \"not-allowed\" | \"crosshair\" | \"ew-resize\" | \"ns-resize\" | \"col-resize\" | \"row-resize\"",
    ),
    raw(
        "shadow",
        "shadow-$",
        "\"none\" | \"2xs\" | \"xs\" | \"sm\" | \"md\" | \"lg\" | \"xl\" | \"2xl\"",
    ),
];

pub const ELEMENT_METHODS: &[(&str, &str)] = &[
    (
        "class",
        "(names: StyleClasses | null | undefined | false): this",
    ),
    ("child", "(node: Child): this"),
    ("children", "(...nodes: Child[]): this"),
    ("on", "(event: string, handler: Handler<any>): this"),
    ("onClick", "(handler: Handler<ClickPayload>): this"),
    ("onMouseDown", "(handler: Handler<MousePayload>): this"),
    ("onMouseUp", "(handler: Handler<MousePayload>): this"),
    ("onMouseMove", "(handler: Handler<MousePayload>): this"),
    ("onHover", "(handler: Handler<HoverPayload>): this"),
    ("onScroll", "(handler: Handler<ScrollPayload>): this"),
    ("onKeyDown", "(handler: Handler<KeyPayload>): this"),
    ("key", "(key: string | number): this"),
    ("id", "(key: string | number): this"),
];

pub const ELEMENT_FIELDS: &[&str] = &["$k", "$s", "$c", "$h", "$x", "$p", "$kv"];

pub const UI_EXPORTS: &[&str] = &[
    "View",
    "div",
    "v_flex",
    "h_flex",
    "text",
    "svg",
    "img",
    "widget",
    "slot",
    "Fragment",
    "jsx",
    "jsxs",
    "isElement",
];

fn fluent_table() -> String {
    let mut table = String::from("[");
    for (index, method) in FLUENT_METHODS.iter().enumerate() {
        if index > 0 {
            table.push(',');
        }
        let kind = match method.param {
            FluentParam::None => 0,
            FluentParam::Length => 1,
            FluentParam::Color => 2,
            FluentParam::Number => 3,
            FluentParam::Raw(_) => 4,
            FluentParam::Count => 5,
        };
        let _ = write!(
            table,
            "[{},{},{kind}]",
            json_string(method.name),
            json_string(method.template)
        );
    }
    table.push(']');
    table
}

const RUNTIME: &str = r#"(() => {
"use strict";
const G = globalThis;
const N = G.__ardiaNative;
const jsonStringify = JSON.stringify;
const jsonParse = JSON.parse;
const MAX_NODES = __MAX_NODES__;
const FLUENT = __FLUENT__;
const KIND = { div: 0, text: 1, svg: 2, img: 3, widget: 4, slot: 5 };
const views = new Map();
const modules = new Map();
const loads = new Map();
const dirty = new Set();
let current = null;
const NO_ORIGIN = Object.freeze({ seq: 0, path: null });
let origin = NO_ORIGIN;
const promiseOrigins = new WeakMap();
const promiseStack = [];
const NativePromise = Promise;
const nativeThen = NativePromise.prototype.then;
const nativeResolve = NativePromise.resolve.bind(NativePromise);
const nativeReject = NativePromise.reject.bind(NativePromise);
const isObjectLike = (value) => value !== null && (typeof value === "object" || typeof value === "function");
const isNativePromise = (value) => (N && typeof N.isPromise === "function" ? N.isPromise(value) : value instanceof NativePromise);
const withOrigin = (captured, run) => {
  const previous = origin;
  origin = captured;
  try { return run(); } finally { origin = previous; }
};
const wrappedThen = function then(onFulfilled, onRejected) {
  const captured = origin;
  if (captured === NO_ORIGIN) return nativeThen.call(this, onFulfilled, onRejected);
  const bind = (callback) => typeof callback === "function" ? (value) => withOrigin(captured, () => callback(value)) : callback;
  return nativeThen.call(this, bind(onFulfilled), bind(onRejected));
};
const resolveBoxed = (value, captured) => new NativePromise((resolve, reject) => {
  const step = (val) => {
    if (!isObjectLike(val)) { resolve([val]); return; }
    let native = false;
    try { native = isNativePromise(val); } catch (error) { reject(error); return; }
    let then;
    try { then = withOrigin(captured, () => val.then); } catch (error) { reject(error); return; }
    if (typeof then !== "function") { resolve([val]); return; }
    nativeThen.call(nativeResolve(), () => {
      let settled = false;
      const onReject = (error) => { if (!settled) { settled = true; reject(error); } };
      const onResolve = (next) => {
        if (settled) return;
        settled = true;
        if (native && (then === wrappedThen || then === nativeThen)) resolve([next]);
        else step(next);
      };
      try { withOrigin(captured, () => Reflect.apply(then, val, [onResolve, onReject])); } catch (error) { onReject(error); }
    });
  };
  step(value);
});
const thenAssimilate = (value, captured, onFulfilled, onRejected) => {
  let native = false;
  try { native = isNativePromise(value); } catch (error) {
    return nativeThen.call(nativeReject(error), onFulfilled, onRejected);
  }
  if (native || !isObjectLike(value)) {
    try {
      const resolved = native ? withOrigin(captured, () => nativeResolve(value)) : nativeResolve(value);
      return nativeThen.call(resolved, onFulfilled, onRejected);
    } catch (error) {
      return nativeThen.call(nativeReject(error), onFulfilled, onRejected);
    }
  }
  return nativeThen.call(
    resolveBoxed(value, captured),
    onFulfilled ? ([resolved]) => onFulfilled(resolved) : undefined,
    onRejected,
  );
};
NativePromise.prototype.then = wrappedThen;
const asyncToGenerator = (body) => function (...args) {
  const captured = origin;
  return new NativePromise((resolve, reject) => {
    const gen = body.apply(this, args);
    const step = (key, arg) => {
      let result;
      try { result = withOrigin(captured, () => gen[key](arg)); } catch (error) { reject(error); return; }
      if (result.done) withOrigin(captured, () => resolve(result.value));
      else thenAssimilate(result.value, captured, (value) => step("next", value), (error) => step("throw", error));
    };
    step("next", undefined);
  });
};
function OverloadYield(value, kind) { this.v = value; this.k = kind; }
function AsyncGenerator(gen, captured) {
  const queue = [];
  const settle = (failed, outcome) => {
    const request = queue.shift();
    if (failed) request.reject(outcome); else request.resolve(outcome);
    if (queue.length > 0) start(queue[0]);
  };
  const resume = (key, arg, passthrough) => {
    let result;
    try { result = withOrigin(captured, () => gen[key](arg)); } catch (error) { settle(true, error); return; }
    const value = result.value;
    if (value instanceof OverloadYield) {
      const delegated = value.k === 1;
      const nextKey = delegated && key === "return" ? "return" : "next";
      thenAssimilate(
        value.v,
        captured,
        (inner) => resume(nextKey, inner, delegated ? inner : undefined),
        (error) => resume("throw", error),
      );
    } else if (result === passthrough) {
      settle(false, { value, done: false });
    } else {
      thenAssimilate(
        value,
        captured,
        (resolved) => settle(false, { value: resolved, done: result.done }),
        (error) => result.done ? settle(true, error) : resume("throw", error),
      );
    }
  };
  const start = ({ key, arg }) => {
    if (key !== "return") { resume(key, arg); return; }
    thenAssimilate(arg, captured, (value) => resume("return", value), (error) => resume("throw", error));
  };
  this._invoke = (key, arg) => new NativePromise((resolve, reject) => {
    queue.push({ key, arg, resolve, reject });
    if (queue.length === 1) start(queue[0]);
  });
}
AsyncGenerator.prototype[Symbol.asyncIterator] = function () { return this; };
for (const key of ["next", "throw", "return"]) {
  AsyncGenerator.prototype[key] = function (arg) { return this._invoke(key, arg); };
}
const wrapAsyncGenerator = (body) => function (...args) {
  return new AsyncGenerator(body.apply(this, args), origin);
};
const awaitAsyncGenerator = (value) => new OverloadYield(value, 0);
const notAnIteratorResult = () => new TypeError("Iterator result is not an object");
const asyncFromSyncIterator = (iterator) => {
  const nextMethod = iterator.next;
  const continueWith = (method, arg, closeOnRejection) => {
    try {
      const result = Reflect.apply(method, iterator, [arg]);
      if (!isObjectLike(result)) throw notAnIteratorResult();
      const done = Boolean(result.done);
      return thenAssimilate(
        result.value,
        origin,
        (value) => ({ value, done }),
        (error) => {
          if (closeOnRejection && !done) {
            try { const close = iterator.return; if (close != null) Reflect.apply(close, iterator, []); } catch {}
          }
          throw error;
        },
      );
    } catch (error) {
      return nativeReject(error);
    }
  };
  const wrapper = {
    next: (arg) => continueWith(nextMethod, arg, true),
    return: (arg) => {
      const close = iterator.return;
      return close == null ? nativeResolve({ value: arg, done: true }) : continueWith(close, arg, false);
    },
    throw: (arg) => {
      const raise = iterator.throw;
      if (raise != null) return continueWith(raise, arg, true);
      try {
        const close = iterator.return;
        if (close != null && !isObjectLike(Reflect.apply(close, iterator, []))) throw notAnIteratorResult();
      } catch (error) {
        return nativeReject(error);
      }
      return nativeReject(new TypeError("The iterator does not provide a 'throw' method"));
    },
    [Symbol.asyncIterator]: () => wrapper,
  };
  return wrapper;
};
const asyncIterator = (iterable) => {
  const asyncMethod = iterable[Symbol.asyncIterator];
  if (asyncMethod != null) return Reflect.apply(asyncMethod, iterable, []);
  const syncMethod = iterable[Symbol.iterator];
  if (syncMethod != null) return asyncFromSyncIterator(Reflect.apply(syncMethod, iterable, []));
  throw new TypeError("Object is not async iterable");
};
const asyncGeneratorDelegate = (inner) => {
  let waiting = false;
  const pump = (key, value) => {
    waiting = true;
    let next;
    try { next = Reflect.apply(inner[key], inner, [value]); } catch (error) { next = nativeReject(error); }
    return { done: false, value: new OverloadYield(next, 1) };
  };
  const delegate = {
    [Symbol.iterator]: () => delegate,
    next: (value) => {
      if (!waiting) return pump("next", value);
      waiting = false;
      return value;
    },
    throw: (value) => {
      if (waiting) {
        waiting = false;
        throw value;
      }
      let raise;
      try { raise = inner.throw; } catch (error) {
        waiting = true;
        return { done: false, value: new OverloadYield(nativeReject(error), 1) };
      }
      if (raise != null) {
        waiting = true;
        let next;
        try { next = Reflect.apply(raise, inner, [value]); } catch (error) { next = nativeReject(error); }
        return { done: false, value: new OverloadYield(next, 1) };
      }
      waiting = true;
      let closing;
      try {
        const close = inner.return;
        if (close == null) {
          closing = nativeReject(new TypeError("The iterator does not provide a 'throw' method"));
        } else {
          closing = thenAssimilate(Reflect.apply(close, inner, []), origin, (res) => {
            if (!isObjectLike(res)) throw notAnIteratorResult();
            throw new TypeError("The iterator does not provide a 'throw' method");
          });
        }
      } catch (error) {
        closing = nativeReject(error);
      }
      return { done: false, value: new OverloadYield(closing, 1) };
    },
    return: (value) => {
      if (waiting) {
        waiting = false;
        return value;
      }
      let close;
      try { close = inner.return; } catch (error) {
        waiting = true;
        return { done: false, value: new OverloadYield(nativeReject(error), 1) };
      }
      if (close == null) return { done: true, value };
      waiting = true;
      let next;
      try { next = Reflect.apply(close, inner, [value]); } catch (error) { next = nativeReject(error); }
      return { done: false, value: new OverloadYield(next, 1) };
    },
  };
  return delegate;
};
Object.defineProperty(G, "babelHelpers", {
  value: Object.freeze({
    asyncToGenerator,
    wrapAsyncGenerator,
    awaitAsyncGenerator,
    asyncIterator,
    asyncGeneratorDelegate,
  }),
  writable: false,
  configurable: false,
  enumerable: false,
});
const flat = (value) => String(value).trim().replace(/\s+/g, "_");
const tokenish = /^[a-z][a-z0-9-]*(\/[0-9]+)?$/;
const formatValue = (kind, value) => {
  if (kind === 1 || kind === 3) {
    const text = flat(value);
    if (text === "full" || text === "auto") return text;
    return "[" + text + "]";
  }
  if (kind === 2) { const text = String(value).trim(); return tokenish.test(text) ? text : "[" + flat(text) + "]"; }
  if (kind === 5) { const count = Number(value); return Number.isFinite(count) && count >= 1 ? String(Math.floor(count)) : null; }
  return flat(value);
};
const pushChild = (list, node) => {
  if (node == null || node === false || node === true) return;
  if (!Array.isArray(node)) { list.push(node); return; }
  const stack = [[node, 0]];
  while (stack.length) {
    const top = stack[stack.length - 1];
    if (top[1] >= top[0].length) { stack.pop(); continue; }
    const item = top[0][top[1]++];
    if (item == null || item === false || item === true) continue;
    if (Array.isArray(item)) stack.push([item, 0]); else list.push(item);
  }
};
class El {
  constructor(kind) { this.$k = kind; this.$s = ""; this.$c = []; this.$h = null; this.$x = null; this.$p = null; this.$kv = null; this.$kp = false; }
  class(names) { if (names) { const text = String(names); this.$s = this.$s ? this.$s + " " + text : text; } return this; }
  child(node) { pushChild(this.$c, node); return this; }
  children(...nodes) { pushChild(this.$c, nodes); return this; }
  on(name, handler) { if (typeof handler === "function") { if (!this.$h) this.$h = {}; this.$h[String(name)] = handler; } return this; }
  onClick(handler) { return this.on("click", handler); }
  onMouseDown(handler) { return this.on("mouseDown", handler); }
  onMouseUp(handler) { return this.on("mouseUp", handler); }
  onMouseMove(handler) { return this.on("mouseMove", handler); }
  onHover(handler) { return this.on("hover", handler); }
  onScroll(handler) { return this.on("scroll", handler); }
  onKeyDown(handler) { return this.on("keyDown", handler); }
  key(value) { this.$kv = value == null ? null : String(value); return this; }
  id(value) { return this.key(value); }
}
for (const [name, template, kind] of FLUENT) {
  El.prototype[name] = kind === 0
    ? function () { return this.class(template); }
    : function (value) { if (value == null) return this; const formatted = formatValue(kind, value); return formatted == null ? this : this.class(template.replace("$", formatted)); };
}
const isElement = (value) => value instanceof El;
const div = () => new El("div");
const v_flex = () => div().class("flex flex-col");
const h_flex = () => div().class("flex flex-row items-center");
const text = (content) => div().child(content == null ? "" : String(content));
const svg = (path) => { const node = new El("svg"); node.$x = String(path ?? ""); return node; };
const img = (src) => { const node = new El("img"); node.$x = String(src ?? ""); return node; };
const slot = (name) => { const node = new El("slot"); node.$x = String(name ?? ""); return node; };
const handlerName = (prop) => prop.length > 2 && prop.startsWith("on") && prop[2] >= "A" && prop[2] <= "Z" ? prop[2].toLowerCase() + prop.slice(3) : null;
const applyProps = (node, props, widgetProps) => {
  for (const name of Object.keys(props)) {
    const value = props[name];
    if (name === "children") { pushChild(node.$c, value); continue; }
    if (name === "class" || name === "className" || name === "style") { if (typeof value === "string") node.class(value); continue; }
    if (name === "key") { node.key(value); continue; }
    const event = handlerName(name);
    if (event && typeof value === "function") { node.on(event, value); continue; }
    if (widgetProps && typeof value !== "function" && value !== undefined) { if (!node.$p) node.$p = {}; node.$p[name] = value; }
  }
  return node;
};
const widget = (name, props) => { const node = new El("widget"); node.$x = String(name ?? ""); applyProps(node, props ?? {}, true); return node; };
function Fragment(props) { const out = []; pushChild(out, props == null ? null : props.children); return out; }
const escKey = (value) => String(value).replace(/%/g, "%25").replace(/\//g, "%2F");
const cloneWithKey = (node, key, composed) => {
  const copy = new El(node.$k);
  copy.$s = node.$s;
  copy.$c = node.$c;
  copy.$h = node.$h;
  copy.$x = node.$x;
  copy.$p = node.$p;
  copy.$kv = key == null ? null : String(key);
  copy.$kp = composed;
  return copy;
};
const keyedText = (value, key, composed) => {
  const node = new El("text");
  node.$x = String(value);
  node.key(key);
  node.$kp = composed;
  return node;
};
const keyed = (out, key) => {
  if (key == null) return out;
  if (out instanceof El) return cloneWithKey(out, key, false);
  if (Array.isArray(out)) {
    const items = [];
    pushChild(items, out);
    const prefix = escKey(key);
    return items.map((item, index) => {
      if (item instanceof El) {
        const child = item.$kp ? item.$kv : item.$kv != null ? "k:" + escKey(item.$kv) : "i:" + index;
        return cloneWithKey(item, prefix + "/" + child, true);
      }
      return keyedText(item, prefix + "/i:" + index, true);
    });
  }
  if (out == null || out === false || out === true) return out;
  return keyedText(out, key, false);
};
class View {
  constructor(props) { this.props = props ?? {}; }
  render() { return div(); }
}
const jsx = (type, props, key) => {
  props = props ?? {};
  if (type === Fragment) return keyed(Fragment(props), key);
  if (typeof type === "function") {
    if (type.prototype instanceof View) throw new TypeError("ardia/ui: class views are mounted by the host; use function components inside JSX");
    return keyed(type(props, current ? current.cx : undefined), key);
  }
  let node;
  let widgetProps = false;
  switch (type) {
    case "div": case "text": node = div(); break;
    case "svg": node = svg(props.path ?? props.src); break;
    case "img": node = img(props.src); break;
    case "slot": node = slot(props.name); break;
    case "widget": node = new El("widget"); node.$x = String(props.name ?? ""); widgetProps = true; break;
    default: throw new TypeError("ardia/ui: unknown element <" + String(type) + ">");
  }
  const consumed = type === "svg" ? ["path", "src"] : type === "img" ? ["src"] : type === "slot" || type === "widget" ? ["name"] : [];
  const rest = {};
  for (const name of Object.keys(props)) if (!consumed.includes(name)) rest[name] = props[name];
  applyProps(node, rest, widgetProps);
  if (key != null) node.key(key);
  return node;
};
const isTextCarrier = (value) => typeof value === "string" || (value !== null && typeof value === "object");
const oldestOrigin = (origins) => {
  let oldest = null;
  for (const seq of origins) {
    if (oldest === null || (seq > 0 && (oldest === 0 || seq < oldest))) oldest = seq;
  }
  return oldest;
};
const markChanged = (view) => {
  view.originSeq = origin.seq;
  view.changedOrigins.add(origin.seq);
  dirty.add(view.id);
};
const makeCx = (view) => ({
  get viewId() { return view.id; },
  get props() { return view.props; },
  notify() {
    if (origin.path !== null) view.notifiedByPath.set(origin.path, origin.seq);
    markChanged(view);
  },
  useState(initial) {
    const index = view.hook++;
    if (index >= view.hooks.length) {
      view.hooks.push(typeof initial === "function" ? initial() : initial);
      view.hookOrigins.push(0);
    }
    const set = (next) => {
      const value = typeof next === "function" ? next(view.hooks[index]) : next;
      if (Object.is(value, view.hooks[index]) && origin.seq === view.hookOrigins[index]) return;
      view.hooks[index] = value;
      view.hookOrigins[index] = origin.seq;
      view.changedHooks.add(index);
      if (origin.path !== null && isTextCarrier(value)) {
        let bound = view.pathHooks.get(origin.path);
        if (!bound) { bound = new Set(); view.pathHooks.set(origin.path, bound); }
        bound.add(index);
      }
      markChanged(view);
    };
    return [view.hooks[index], set];
  },
  useRef(initial) {
    const index = view.hook++;
    if (index >= view.hooks.length) {
      view.hooks.push({ current: initial });
      view.hookOrigins.push(0);
    }
    return view.hooks[index];
  },
});
const MAX_CONTAINS_VISITS = 64;
const MAX_CONTAINS_DEPTH = 6;
const mayContainValue = (root, target) => {
  if (Object.is(root, target)) return true;
  const seen = new Set();
  const stack = [[root, 0]];
  let truncated = false;
  while (stack.length > 0 && seen.size < MAX_CONTAINS_VISITS) {
    const [item, depth] = stack.pop();
    if (!item || typeof item !== "object" || seen.has(item)) continue;
    seen.add(item);
    try {
      for (const key of Object.keys(item)) {
        const desc = Object.getOwnPropertyDescriptor(item, key);
        if (!desc || !("value" in desc)) continue;
        const child = desc.value;
        if (Object.is(child, target)) return true;
        if (child && typeof child === "object") {
          if (depth < MAX_CONTAINS_DEPTH) stack.push([child, depth + 1]);
          else truncated = true;
        }
      }
    } catch {
      truncated = true;
    }
  }
  return truncated || stack.length > 0;
};
const resolveValueOrigin = (view, path, value) => {
  const bound = [...(view.pathHooks.get(path) ?? [])].filter((index) => view.changedHooks.has(index));
  if (bound.length > 0) {
    const matching = bound.filter((index) => mayContainValue(view.hooks[index], value));
    const writers = matching.length > 0 ? matching : bound;
    return oldestOrigin(writers.map((index) => view.hookOrigins[index]));
  }
  const notified = view.notifiedByPath.get(path);
  if (notified !== undefined) return notified;
  const previous = view.widgetOrigins.get(path);
  if (previous && previous.value === value) return previous.origin;
  if (view.changedHooks.size > 0) return oldestOrigin([...view.changedHooks].map((index) => view.hookOrigins[index]));
  return oldestOrigin(view.changedOrigins) ?? 0;
};
const flatten = (root, view) => {
  const out = [];
  const vo = [];
  const nextWidgetOrigins = new Map();
  const widgetPaths = new Set();
  const stack = [[root, "0"]];
  while (stack.length) {
    if (out.length >= MAX_NODES) throw new RangeError("ardia/ui: the view has more than " + MAX_NODES + " nodes");
    const [node, path] = stack.pop();
    if (!(node instanceof El)) { out.push([1, null, String(node), null, 0, null, null]); continue; }
    let handlers = null;
    if (node.$h) {
      handlers = {};
      for (const name of Object.keys(node.$h)) { handlers[name] = view.handlers.length; view.handlers.push([node.$h[name], path]); }
    }
    const children = node.$c;
    const nodeIndex = out.length;
    if (node.$k === "widget") widgetPaths.add(path);
    if (node.$k === "widget" && node.$p && typeof node.$p.value === "string") {
      const valueOrigin = resolveValueOrigin(view, path, node.$p.value);
      nextWidgetOrigins.set(path, { value: node.$p.value, origin: valueOrigin });
      if (valueOrigin > 0) vo.push([nodeIndex, valueOrigin]);
    }
    out.push([KIND[node.$k] ?? 0, node.$s || null, node.$x, handlers, children.length, node.$p, node.$kv]);
    for (let index = children.length - 1; index >= 0; index--) {
      const child = children[index];
      const seg = child instanceof El && child.$kv != null ? "k:" + child.$kv.length + ":" + child.$kv : "i:" + index;
      stack.push([child, path + "/" + seg]);
    }
  }
  view.widgetOrigins = nextWidgetOrigins;
  for (const path of view.pathHooks.keys()) if (!widgetPaths.has(path)) view.pathHooks.delete(path);
  view.changedHooks.clear();
  view.changedOrigins.clear();
  view.notifiedByPath.clear();
  return jsonStringify({ g: view.gen, o: view.originSeq, vo, n: out });
};
const releaseView = (view) => {
  for (const off of [...view.subs]) off();
  view.subs.clear();
  if (views.get(view.id) === view) views.delete(view.id);
  dirty.delete(view.id);
};
const ui = Object.freeze({
  View, div, v_flex, h_flex, text, svg, img, widget, slot, Fragment, jsx, jsxs: jsx, isElement,
  load(spec) {
    loads.set(spec, { state: "pending" });
    import(spec).then(
      (namespace) => { modules.set(spec, namespace); loads.set(spec, { state: "ok" }); },
      (error) => { loads.set(spec, { state: "error", error }); },
    );
  },
  loadStatus(spec) {
    const status = loads.get(spec);
    if (!status) return "missing";
    if (status.state === "error") { loads.delete(spec); throw status.error; }
    return status.state;
  },
  mount(id, spec, exportName, propsJson, generationBase) {
    const namespace = modules.get(spec);
    if (!namespace) throw new Error("ardia/ui: module " + spec + " is not loaded");
    const target = namespace[exportName];
    if (typeof target !== "function") throw new TypeError("ardia/ui: " + spec + " has no view export named " + exportName);
    const props = jsonParse(propsJson);
    const gen = Number.isFinite(generationBase) && generationBase > 0 ? generationBase : 0;
    const view = { id, hooks: [], hookOrigins: [], changedHooks: new Set(), pathHooks: new Map(), changedOrigins: new Set(), notifiedByPath: new Map(), widgetOrigins: new Map(), hook: 0, handlers: [], gen, originSeq: 0, props, cx: null, render: null, hasAsyncError: false, asyncError: null, subs: new Set() };
    view.cx = makeCx(view);
    views.set(id, view);
    if (target.prototype && typeof target.prototype.render === "function") {
      const previous = current;
      current = view;
      let instance;
      try {
        instance = new target(props, view.cx);
      } catch (error) {
        releaseView(view);
        throw error;
      } finally {
        current = previous;
      }
      view.render = () => instance.render(view.cx);
    } else {
      view.render = () => target(props, view.cx);
    }
  },
  unmount(id) { const view = views.get(id); if (view) releaseView(view); },
  render(id) {
    const view = views.get(id);
    if (!view) throw new Error("ardia/ui: view " + id + " is not mounted");
    if (view.hasAsyncError) { const error = view.asyncError; view.hasAsyncError = false; view.asyncError = null; throw error; }
    view.handlers = [];
    view.hook = 0;
    view.gen++;
    const previous = current;
    current = view;
    try {
      let tree = view.render();
      if (!(tree instanceof El)) tree = div().child(tree);
      return flatten(tree, view);
    } finally {
      current = previous;
    }
  },
  dispatch(id, gen, handler, payloadJson, seq) {
    const view = views.get(id);
    if (!view || view.gen !== gen) return false;
    const entry = view.handlers[handler];
    if (!entry) return false;
    const [callback, path] = entry;
    const previous = current;
    current = view;
    try {
      withOrigin(seq > 0 ? { seq, path } : NO_ORIGIN, () => {
        const result = callback(jsonParse(payloadJson), view.cx);
        if (isObjectLike(result)) {
          const onError = (error) => {
            view.hasAsyncError = true;
            view.asyncError = error === undefined ? new Error("async handler rejected") : error;
            dirty.add(view.id);
          };
          let native = false;
          try { native = isNativePromise(result); } catch (error) { onError(error); return; }
          if (native) {
            try {
              const then = result.then;
              if (typeof then === "function") Reflect.apply(then, result, [() => {}, onError]);
              else nativeThen.call(result, () => {}, onError);
            } catch (error) {
              onError(error);
            }
            return;
          }
          thenAssimilate(result, origin, () => {}, onError);
        }
      });
    } finally {
      current = previous;
    }
    return true;
  },
  takeDirty() { const out = [...dirty]; dirty.clear(); return jsonStringify(out); },
});
const pending = new Map();
let nextCall = 1;
const listeners = new Map();
const host = Object.freeze({
  callSync(module, name, args) {
    const outcome = jsonParse(N.callSync(module, name, jsonStringify(args)));
    if (Object.prototype.hasOwnProperty.call(outcome, "e")) throw new Error(outcome.e);
    return outcome.v;
  },
  callAsync(module, name, args) {
    const id = nextCall++;
    return new NativePromise((resolve, reject) => {
      pending.set(id, [resolve, reject]);
      N.callAsync(id, module, name, jsonStringify(args));
    });
  },
  settle(id, ok, payload) {
    const entry = pending.get(id);
    if (!entry) return;
    pending.delete(id);
    if (ok) entry[0](jsonParse(payload)); else entry[1](new Error(payload));
  },
  promiseInit(promise) {
    if (origin !== NO_ORIGIN && isObjectLike(promise)) promiseOrigins.set(promise, origin);
  },
  promiseBefore(promise) {
    promiseStack.push(origin);
    origin = (isObjectLike(promise) && promiseOrigins.get(promise)) || NO_ORIGIN;
  },
  promiseAfter() {
    origin = promiseStack.pop() ?? NO_ORIGIN;
  },
  endTurn() {
    promiseStack.length = 0;
    origin = NO_ORIGIN;
  },
  event(module, name) {
    const key = module + "\u0000" + name;
    return Object.freeze({
      on(callback) {
        if (typeof callback !== "function") throw new TypeError("ardia: event listeners must be functions");
        const owner = current;
        let bucket = listeners.get(key);
        if (!bucket) { bucket = { order: new Set(), byCallback: new Map() }; listeners.set(key, bucket); }
        let byOwner = bucket.byCallback.get(callback);
        if (!byOwner) { byOwner = new Map(); bucket.byCallback.set(callback, byOwner); }
        const existing = byOwner.get(owner);
        if (existing) return existing.off;
        const record = { callback, owner, active: true, off: null };
        record.off = () => {
          if (!record.active) return;
          record.active = false;
          bucket.order.delete(record);
          if (byOwner.get(owner) === record) byOwner.delete(owner);
          if (byOwner.size === 0 && bucket.byCallback.get(callback) === byOwner) bucket.byCallback.delete(callback);
          if (bucket.order.size === 0 && listeners.get(key) === bucket) listeners.delete(key);
          if (owner) owner.subs.delete(record.off);
        };
        byOwner.set(owner, record);
        bucket.order.add(record);
        if (owner) owner.subs.add(record.off);
        return record.off;
      },
    });
  },
  emit(module, name, payload) {
    const bucket = listeners.get(module + "\u0000" + name);
    if (!bucket) return "[]";
    const records = [...bucket.order];
    const value = jsonParse(payload);
    const failures = [];
    for (const record of records) {
      if (!record.active) continue;
      const callback = record.callback;
      const previous = current;
      current = record.owner;
      try {
        callback(value);
      } catch (error) {
        const safeClip = (raw, limit) => {
          let out = "";
          let count = 0;
          for (const ch of raw) {
            if (count >= limit) break;
            const code = ch.codePointAt(0);
            out += code >= 0xd800 && code <= 0xdfff ? "\uFFFD" : ch;
            count++;
          }
          return out;
        };
        let message = "host event subscriber threw";
        let stack = null;
        try {
          const raw = error && typeof error === "object" ? error.message : undefined;
          message = safeClip(typeof raw === "string" ? raw : String(error), 4096);
        } catch {}
        try {
          const raw = error && typeof error === "object" ? error.stack : undefined;
          if (typeof raw === "string") stack = safeClip(raw, 16384);
        } catch {}
        failures.push({
          view: record.owner ? record.owner.id : null,
          message,
          stack,
        });
      } finally {
        current = previous;
      }
    }
    return jsonStringify(failures);
  },
});
const show = (args) => args.map((value) => typeof value === "string" ? value : (() => { try { return jsonStringify(value); } catch { return String(value); } })()).join(" ");
const console = Object.freeze({
  log: (...args) => N.log("info", show(args)),
  info: (...args) => N.log("info", show(args)),
  warn: (...args) => N.log("warn", show(args)),
  error: (...args) => N.log("error", show(args)),
  debug: (...args) => N.log("debug", show(args)),
});
for (const [name, value] of [["__ardiaUi", ui], ["__ardiaHost", host], ["console", console]]) {
  Object.defineProperty(G, name, { value, writable: false, configurable: false, enumerable: false });
}
})();
"#;

pub fn runtime_source(max_nodes: usize) -> String {
    RUNTIME
        .replace("__MAX_NODES__", &max_nodes.to_string())
        .replace("__FLUENT__", &fluent_table())
}

pub fn ui_module_source() -> String {
    let mut source = String::from("const __ui = globalThis.__ardiaUi;\n");
    for name in UI_EXPORTS {
        let _ = writeln!(source, "export const {name} = __ui.{name};");
    }
    source
}

pub fn jsx_runtime_source() -> &'static str {
    "const __ui = globalThis.__ardiaUi;\nexport const jsx = __ui.jsx;\nexport const jsxs = __ui.jsx;\nexport const Fragment = __ui.Fragment;\n"
}

pub fn widgets_module_source(names: &[String]) -> String {
    let mut source = String::from("const __ui = globalThis.__ardiaUi;\n");
    for name in names {
        let _ = writeln!(
            source,
            "export const {name} = (props) => __ui.widget({}, props);",
            json_string(name)
        );
    }
    source
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{ThemePalette, compile};

    #[test]
    fn every_fluent_template_compiles_to_a_known_style() {
        let palette = ThemePalette::dark();
        for method in FLUENT_METHODS {
            let sample = match method.param {
                FluentParam::None => method.template.to_owned(),
                FluentParam::Length => method.template.replace('$', "[8]"),
                FluentParam::Color => method.template.replace('$', "[#1e1e2e]"),
                FluentParam::Number => method.template.replace('$', "[0.5]"),
                FluentParam::Count => method.template.replace('$', "2"),
                FluentParam::Raw(_) => method
                    .template
                    .replace('$', "pointer")
                    .replace("shadow-pointer", "shadow-md"),
            };
            let compiled = compile(&sample, &palette);
            assert!(
                compiled.unknown.is_empty(),
                "{} -> {sample} is unknown",
                method.name
            );
        }
    }

    #[test]
    fn fluent_names_never_shadow_element_methods_or_fields() {
        for field in ELEMENT_FIELDS {
            assert!(
                RUNTIME.contains(&format!("this.{field} = ")),
                "{field} is not an element field"
            );
        }
        for method in FLUENT_METHODS {
            assert!(
                !ELEMENT_METHODS.iter().any(|(name, _)| *name == method.name),
                "{} collides",
                method.name
            );
            assert!(
                !ELEMENT_FIELDS.contains(&method.name),
                "{} collides with a field",
                method.name
            );
            assert!(crate::host_module::is_identifier(method.name));
        }
    }
}
