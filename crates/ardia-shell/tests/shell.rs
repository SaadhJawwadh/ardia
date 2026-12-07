mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use ardia_shell::ShellView;
use ardia_shell::{
    ErrorKind, HostModule, MountSpec, NativeWidget, NativeWidgetRegistry, NodeKind, Signature,
    ThemePalette, WidgetContext, WidgetEmitter, generate_dts,
};
use common::*;
use gpui::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Render, RenderOnce, Styled, TestAppContext, Window, div,
};
use parking_lot::Mutex;
use serde_json::json;

const COUNTER: &str = r#"
import { View, v_flex, div, text } from "ardia/ui";
export default class Counter extends View {
  count = 0;
  render(cx) {
    return v_flex().size_full().gap(8).p(12).bg("surface")
      .child(text(`count ${this.count}`).text_color("foreground").text_sm())
      .child(div().class("flex-1 cursor-pointer hover:bg-surface-hover").onClick(() => { this.count += 1; cx.notify(); }));
  }
}
"#;

#[gpui::test]
fn fluent_class_view_updates_through_notify_after_a_real_click(app: &mut TestAppContext) {
    let runtime = spawn(config(&[("counter.js", COUNTER)]));
    let (view, mut cx) = open(app, &runtime, MountSpec::new("counter.js"));
    assert_eq!(view_texts(&view, &mut cx), vec!["count 0"]);
    let renders_before = runtime.stats().js_renders();
    click_center(&mut cx);
    wait_for_text(&view, &mut cx, "count 1");
    assert_eq!(runtime.stats().js_renders(), renders_before + 1);
    let snapshot = snapshot(&view, &mut cx).unwrap();
    let root_style = snapshot.style(&snapshot.nodes[0]).expect("root style");
    assert!(root_style.unknown.is_empty(), "{:?}", root_style.unknown);
    assert!(root_style.base.background.is_some());
}

const APP_TSX: &str = r#"
import { Button } from "./components/button";
import type { ViewContext } from "ardia/ui";
interface Props { start: number }
export default function App(props: Props, cx: ViewContext<Props>) {
  const [n, setN] = cx.useState<number>(props.start);
  return (
    <div class="flex flex-col gap-2 p-4">
      <text class="text-foreground">{`n=${n}`}</text>
      <>
        <Button label="inc" onPress={() => setN((value: number) => value + 1)} />
      </>
    </div>
  );
}
"#;

const BUTTON_TSX: &str = r#"
export function Button(props: { label: string; onPress: () => void }) {
  return <div class="px-2 py-1 rounded-md bg-accent cursor-pointer" onClick={props.onPress}>{props.label}</div>;
}
"#;

#[gpui::test]
fn tsx_function_components_hooks_and_relative_imports(app: &mut TestAppContext) {
    let runtime = spawn(config(&[
        ("main.tsx", APP_TSX),
        ("components/button.tsx", BUTTON_TSX),
    ]));
    let (view, mut cx) = open(
        app,
        &runtime,
        MountSpec::new("main.tsx").props(json!({ "start": 41 })),
    );
    assert_eq!(view_texts(&view, &mut cx), vec!["n=41", "inc"]);
    let snapshot = snapshot(&view, &mut cx).unwrap();
    let handler = click_handler(&snapshot).expect("the button has a click handler");
    let id = view_id(&view, &mut cx);
    assert!(runtime.dispatch(id, snapshot.generation, handler, &json!({ "x": 1, "y": 2 })));
    wait_for_text(&view, &mut cx, "n=42");
    let stale = runtime.dispatch(id, snapshot.generation, handler, &json!({}));
    assert!(stale, "the message is accepted");
    settle(&view, &mut cx);
    assert_eq!(
        view_texts(&view, &mut cx),
        vec!["n=42", "inc"],
        "stale generations are ignored"
    );
}

#[gpui::test]
fn a_handler_without_notify_commits_nothing(app: &mut TestAppContext) {
    let source = r#"
import { div } from "ardia/ui";
let hits = 0;
export default function Quiet() { return div().child(`hits ${hits}`).onClick(() => { hits += 1; }); }
"#;
    let runtime = spawn(config(&[("quiet.js", source)]));
    let (view, mut cx) = open(app, &runtime, MountSpec::new("quiet.js"));
    let commits = runtime.stats().commits();
    let snapshot = snapshot(&view, &mut cx).unwrap();
    let handler = click_handler(&snapshot).unwrap();
    runtime.dispatch(
        view_id(&view, &mut cx),
        snapshot.generation,
        handler,
        &json!({}),
    );
    settle(&view, &mut cx);
    assert_eq!(runtime.stats().commits(), commits);
    assert_eq!(view_texts(&view, &mut cx), vec!["hits 0"]);
}

fn test_module() -> HostModule {
    HostModule::new("ardia/test")
        .doc("A host module used by the ardia-shell tests.")
        .sync_fn(
            "add",
            Signature::new()
                .param("a", "number")
                .param("b", "number")
                .returns("number"),
            |args| {
                let sum: f64 = args.iter().filter_map(|value| value.as_f64()).sum();
                Ok(json!(sum))
            },
        )
        .async_fn(
            "later",
            Signature::new().param("value", "string").returns("string"),
            |args, responder| {
                let value = args
                    .first()
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_owned();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(5));
                    responder.resolve(json!(format!("later:{value}")));
                });
            },
        )
        .async_fn(
            "refuse",
            Signature::new().returns("never"),
            |_, responder| responder.reject("denied by host"),
        )
        .event("tick", "number")
        .with_doc("tick", "Fires whenever the host ticks.")
}

const HOST_APP: &str = r#"
import { add, later, refuse, tick } from "ardia/test";
import { div, text } from "ardia/ui";
export default function App(props, cx) {
  const [value, setValue] = cx.useState("idle");
  const [refused, setRefused] = cx.useState("no");
  const [ticks, setTicks] = cx.useState(0);
  const started = cx.useRef(false);
  if (!started.current) {
    started.current = true;
    later("x").then(setValue);
    refuse().catch((error) => setRefused(error.message));
    tick.on((n) => setTicks(n));
  }
  return div()
    .child(text(`sum ${add(2, 3)}`))
    .child(text(`value ${value}`))
    .child(text(`refused ${refused}`))
    .child(text(`ticks ${ticks}`));
}
"#;

#[gpui::test]
fn host_modules_answer_sync_async_and_events(app: &mut TestAppContext) {
    let runtime = spawn(config(&[("host.js", HOST_APP)]).host_module(test_module()));
    let (view, mut cx) = open(app, &runtime, MountSpec::new("host.js"));
    assert!(view_texts(&view, &mut cx).contains(&"sum 5".to_owned()));
    wait_for_text(&view, &mut cx, "value later:x");
    wait_for_text(&view, &mut cx, "refused denied by host");
    let emitter = runtime
        .emitter("ardia/test", "tick")
        .expect("tick is an event");
    assert!(runtime.emitter("ardia/test", "add").is_none());
    assert!(emitter.emit(&json!(7)));
    wait_for_text(&view, &mut cx, "ticks 7");
}

#[gpui::test]
fn misspelled_host_imports_fail_at_link_time(app: &mut TestAppContext) {
    let source = r#"import { ad } from "ardia/test"; export default () => null;"#;
    let missing = r#"import { x } from "./nowhere"; export default () => null;"#;
    let broken = "export default function App( { return <div> }";
    let runtime = spawn(
        config(&[
            ("typo.js", source),
            ("missing.js", missing),
            ("broken.tsx", broken),
        ])
        .host_module(test_module()),
    );
    let (view, mut cx) = open(app, &runtime, MountSpec::new("typo.js"));
    let (kind, message) = failure(&view, &mut cx).expect("the view failed to load");
    assert_eq!(kind, ErrorKind::Link, "{message}");
    assert!(message.contains("ad"), "{message}");
    let error = runtime.load_blocking("missing.js", TIMEOUT).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Link, "{}", error.message);
    let error = runtime.load_blocking("broken.tsx", TIMEOUT).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Syntax, "{}", error.message);
    assert!(error.message.contains("broken.tsx"), "{}", error.message);
}

struct Badge {
    renders: Arc<AtomicUsize>,
    emitter: Arc<Mutex<Option<WidgetEmitter>>>,
}

impl NativeWidget for Badge {
    fn props_type(&self) -> &str {
        "{ label: string }"
    }

    fn events(&self) -> &[(&'static str, &'static str)] {
        &[("press", "{ times: number }")]
    }

    fn doc(&self) -> Option<&str> {
        Some("A test badge.")
    }

    fn render(&self, cx: WidgetContext<'_>, _: &mut Window, _: &mut App) -> AnyElement {
        self.renders.fetch_add(1, Ordering::SeqCst);
        *self.emitter.lock() = Some(cx.emitter.clone());
        div()
            .id(cx.id.clone())
            .child(cx.prop_str("label").unwrap_or("").to_owned())
            .into_any_element()
    }
}

const WIDGET_APP: &str = r#"
import { Badge } from "ardia/widgets";
export default function App(props: {}, cx: any) {
  const [times, setTimes] = cx.useState(0);
  return (
    <div class="flex gap-2">
      <text>{`times ${times}`}</text>
      <Badge label="hi" class="p-1" onPress={(payload: { times: number }) => setTimes(payload.times)} />
      <widget name="Missing" />
    </div>
  );
}
"#;

#[gpui::test]
fn native_widgets_render_and_emit_events(app: &mut TestAppContext) {
    let renders = Arc::new(AtomicUsize::new(0));
    let emitter = Arc::new(Mutex::new(None));
    let mut widgets = NativeWidgetRegistry::new();
    widgets
        .register(
            "Badge",
            Arc::new(Badge {
                renders: renders.clone(),
                emitter: emitter.clone(),
            }),
        )
        .unwrap();
    assert!(
        widgets
            .register(
                "badge",
                Arc::new(Badge {
                    renders: renders.clone(),
                    emitter: emitter.clone()
                })
            )
            .is_err()
    );
    let runtime = spawn(config(&[("widgets.tsx", WIDGET_APP)]).widgets(Arc::new(widgets)));
    let (view, mut cx) = open(app, &runtime, MountSpec::new("widgets.tsx"));
    let snapshot = snapshot(&view, &mut cx).unwrap();
    let widget = snapshot
        .nodes
        .iter()
        .find_map(|node| match &node.kind {
            NodeKind::Widget(widget) if widget.name.as_ref() == "Badge" => Some(widget.clone()),
            _ => None,
        })
        .expect("a Badge node");
    assert_eq!(widget.props, json!({ "label": "hi" }));
    assert!(
        renders.load(Ordering::SeqCst) > 0,
        "the native widget rendered"
    );
    let emitter_slot = emitter;
    let emitter = emitter_slot
        .lock()
        .clone()
        .expect("the widget captured its emitter");
    assert!(emitter.listens("press"));
    assert_eq!(emitter.emit_seq("missing", &json!(null)), None);
    let seq = emitter
        .emit_seq("press", &json!({ "times": 3 }))
        .expect("the press was queued");
    assert!(
        emitter.event_seq() < seq,
        "the snapshot the widget rendered from predates its own event"
    );
    wait_for_text(&view, &mut cx, "times 3");
    let after = common::snapshot(&view, &mut cx).unwrap();
    assert!(
        after.event_seq >= seq,
        "the snapshot committed after the press records that the worker handled it"
    );
    let rendered = emitter_slot
        .lock()
        .clone()
        .expect("the widget captured its latest emitter");
    assert!(rendered.event_seq() >= seq);
    let next = rendered
        .emit_seq("press", &json!({ "times": 4 }))
        .expect("the second press was queued");
    assert!(next > seq, "event sequence numbers only grow");
    wait_for_text(&view, &mut cx, "times 4");
    assert!(common::snapshot(&view, &mut cx).unwrap().event_seq >= next);
}

#[gpui::test]
fn palette_changes_restyle_live_views(app: &mut TestAppContext) {
    let source = r#"import { div } from "ardia/ui"; export default () => div().class("bg-surface size-full");"#;
    let runtime = spawn(config(&[("palette.js", source)]));
    let (view, mut cx) = open(app, &runtime, MountSpec::new("palette.js"));
    let before = snapshot(&view, &mut cx).unwrap();
    let dark = before
        .style(&before.nodes[0])
        .unwrap()
        .base
        .background
        .clone();
    runtime.set_palette(ThemePalette::light());
    settle(&view, &mut cx);
    let after = snapshot(&view, &mut cx).unwrap();
    let light = after
        .style(&after.nodes[0])
        .unwrap()
        .base
        .background
        .clone();
    assert_ne!(dark, light);
    assert_eq!(
        light,
        Some(ThemePalette::light().get("surface").unwrap().into())
    );
}

struct Holder {
    child: Option<Entity<ShellView>>,
}

impl Render for Holder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut root = div().size_full();
        if let Some(child) = &self.child {
            root = root.child(child.clone());
        }
        root
    }
}

#[gpui::test]
fn dropping_the_view_unmounts_it(app: &mut TestAppContext) {
    let runtime = spawn(config(&[("counter.js", COUNTER)]));
    let mounted = runtime.clone();
    let (holder, cx) = app.add_window_view(move |_, cx| Holder {
        child: Some(cx.new(|cx| ShellView::manual(mounted, MountSpec::new("counter.js"), cx))),
    });
    let mut cx = cx.clone();
    let view = holder.read_with(&cx, |holder, _| holder.child.clone().unwrap());
    settle(&view, &mut cx);
    let id = view_id(&view, &mut cx);
    let generation = snapshot(&view, &mut cx).unwrap().generation;
    let weak = view.downgrade();
    drop(view);
    holder.update(&mut cx, |holder, cx| {
        holder.child = None;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(
        weak.upgrade().is_none(),
        "the ShellView entity was released"
    );
    assert!(runtime.barrier(TIMEOUT));
    let commits = runtime.stats().commits();
    assert!(runtime.dispatch(id, generation, 0, &json!({})));
    assert!(runtime.barrier(TIMEOUT));
    assert_eq!(
        runtime.stats().commits(),
        commits,
        "an unmounted view never renders again"
    );
}

#[gpui::test]
fn every_fluent_and_element_method_is_callable(app: &mut TestAppContext) {
    let names: Vec<&str> = ardia_shell::ui_runtime::FLUENT_METHODS
        .iter()
        .map(|method| method.name)
        .chain(
            ardia_shell::ui_runtime::ELEMENT_METHODS
                .iter()
                .map(|(name, _)| *name),
        )
        .collect();
    let source = format!(
        "import {{ div, text }} from \"ardia/ui\";\nconst names = {};\nexport default () => text(names.filter((name) => typeof div()[name] !== \"function\").join(\",\") || \"all callable\");",
        serde_json::to_string(&names).unwrap()
    );
    let runtime = spawn(config(&[("methods.js", source.as_str())]));
    let (view, mut cx) = open(app, &runtime, MountSpec::new("methods.js"));
    assert_eq!(view_texts(&view, &mut cx), vec!["all callable"]);
}

#[test]
fn generated_dts_covers_ui_jsx_widgets_and_host_modules() {
    let mut widgets = NativeWidgetRegistry::new();
    widgets
        .register(
            "Badge",
            Arc::new(Badge {
                renders: Arc::default(),
                emitter: Arc::default(),
            }),
        )
        .unwrap();
    let dts = generate_dts(&[test_module()], &widgets, &ThemePalette::dark());
    for needle in [
        "declare module \"ardia/ui\" {",
        "declare module \"ardia/ui/jsx-runtime\" {",
        "declare module \"ardia/widgets\" {",
        "declare module \"ardia/test\" {",
        "export type ThemeToken = ",
        "\"surface\"",
        "export type StyleToken = ",
        "v_flex(): Element;",
        "gap(value: Length): this;",
        "bg(value: Color): this;",
        "size_full(): this;",
        "onClick(handler: Handler<ClickPayload>): this;",
        "interface IntrinsicElements",
        "interface IntrinsicAttributes { key?: string | number }",
        "export function Badge(props: Omit<EventProps, \"children\" | \"onPress\"> & ({ label: string }) & { onPress?: Handler<{ times: number }>; }): Element;",
        "export function add(a: number, b: number): number;",
        "export function later(value: string): Promise<string>;",
        "export const tick: { on(callback: (payload: number) => void): () => void };",
        "/** Fires whenever the host ticks. */",
    ] {
        assert!(dts.contains(needle), "missing {needle:?} in\n{dts}");
    }
    for method in ardia_shell::ui_runtime::FLUENT_METHODS {
        assert!(
            dts.contains(&format!("    {}(", method.name)),
            "{} is undocumented",
            method.name
        );
    }
}

struct Probe;

impl NativeWidget for Probe {
    fn props_type(&self) -> &str {
        "{ label: string }"
    }

    fn render(&self, cx: WidgetContext<'_>, _: &mut Window, _: &mut App) -> AnyElement {
        ProbeLabel {
            label: cx.prop_str("label").unwrap_or("").to_owned(),
        }
        .into_any_element()
    }
}

#[derive(IntoElement)]
struct ProbeLabel {
    label: String,
}

impl RenderOnce for ProbeLabel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let label = self.label;
        let kept = window.use_keyed_state("probe-first-label", cx, move |_, _| label);
        let shown = kept.read(cx).clone();
        div()
            .debug_selector(move || format!("probe:{shown}"))
            .size(gpui::px(10.0))
    }
}

const KEYED_PROBES: &str = r#"
import { Probe } from "ardia/widgets";
export default function App(props: {}, cx: any) {
  const [flipped, setFlipped] = cx.useState(false);
  const rows = flipped ? ["b", "a"] : ["a", "b"];
  return (
    <div class="flex flex-col size-full" onClick={() => setFlipped(!flipped)}>
      {rows.map((row) => (
        <div key={row}>
          <Probe label={row} />
        </div>
      ))}
    </div>
  );
}
"#;

#[gpui::test]
fn keyed_wrappers_give_stateful_widgets_their_own_identity(app: &mut TestAppContext) {
    let mut widgets = NativeWidgetRegistry::new();
    widgets.register("Probe", Arc::new(Probe)).unwrap();
    let runtime = spawn(config(&[("probes.tsx", KEYED_PROBES)]).widgets(Arc::new(widgets)));
    let (view, mut cx) = open(app, &runtime, MountSpec::new("probes.tsx"));
    let snapshot = snapshot(&view, &mut cx).unwrap();
    let keys: Vec<String> = snapshot
        .nodes
        .iter()
        .filter_map(|node| node.key.as_ref().map(|key| key.to_string()))
        .collect();
    assert_eq!(keys, vec!["a", "b"]);
    cx.run_until_parked();
    let a = cx
        .debug_bounds("probe:a")
        .expect("the first row keeps its own state");
    let b = cx
        .debug_bounds("probe:b")
        .expect("the second row keeps its own state");
    assert!(a.top() < b.top(), "{a:?} {b:?}");
    click_center(&mut cx);
    wait_for(&view, &mut cx, "the rows swap", |view| {
        view.snapshot().is_some_and(|snapshot| {
            snapshot
                .nodes
                .iter()
                .filter_map(|node| node.key.as_ref().map(|key| key.to_string()))
                .collect::<Vec<_>>()
                == vec!["b", "a"]
        })
    });
    settle(&view, &mut cx);
    let a = cx
        .debug_bounds("probe:a")
        .expect("row a still shows its own state");
    let b = cx
        .debug_bounds("probe:b")
        .expect("row b still shows its own state");
    assert!(
        b.top() < a.top(),
        "state follows the key when rows reorder: {a:?} {b:?}"
    );
}

struct EagerProbe;

impl NativeWidget for EagerProbe {
    fn props_type(&self) -> &str {
        "{ label: string }"
    }

    fn render(&self, cx: WidgetContext<'_>, window: &mut Window, app: &mut App) -> AnyElement {
        let label = cx.prop_str("label").unwrap_or("").to_owned();
        let kept = window.use_keyed_state(cx.id, app, move |_, _| label);
        let shown = kept.read(app).clone();
        div()
            .debug_selector(move || format!("eager:{shown}"))
            .size(gpui::px(10.0))
            .into_any_element()
    }
}

const KEYED_EAGER_PROBES: &str = r#"
import { EagerProbe } from "ardia/widgets";
export default function App(props: {}, cx: any) {
  const [flipped, setFlipped] = cx.useState(false);
  const rows = flipped ? ["b", "a"] : ["a", "b"];
  return (
    <div class="flex flex-col size-full" onClick={() => setFlipped(!flipped)}>
      {rows.map((row) => (
        <div key={row}>
          <EagerProbe label={row} />
        </div>
      ))}
    </div>
  );
}
"#;

#[gpui::test]
fn widget_state_taken_while_materializing_follows_its_keyed_row(app: &mut TestAppContext) {
    let mut widgets = NativeWidgetRegistry::new();
    widgets
        .register("EagerProbe", Arc::new(EagerProbe))
        .unwrap();
    let runtime = spawn(config(&[("eager.tsx", KEYED_EAGER_PROBES)]).widgets(Arc::new(widgets)));
    let (view, mut cx) = open(app, &runtime, MountSpec::new("eager.tsx"));
    cx.run_until_parked();
    let a = cx.debug_bounds("eager:a").expect("row a has its own draft");
    let b = cx.debug_bounds("eager:b").expect("row b has its own draft");
    assert!(a.top() < b.top(), "{a:?} {b:?}");
    click_center(&mut cx);
    wait_for(&view, &mut cx, "the rows swap", |view| {
        view.snapshot().is_some_and(|snapshot| {
            snapshot
                .nodes
                .iter()
                .filter_map(|node| node.key.as_ref().map(|key| key.to_string()))
                .collect::<Vec<_>>()
                == vec!["b", "a"]
        })
    });
    settle(&view, &mut cx);
    let a = cx.debug_bounds("eager:a").expect("row a kept its draft");
    let b = cx.debug_bounds("eager:b").expect("row b kept its draft");
    assert!(
        b.top() < a.top(),
        "state a widget takes before layout stays with its row key: {a:?} {b:?}"
    );
}

#[gpui::test]
fn native_await_and_unrelated_updates_preserve_per_input_value_origin(app: &mut TestAppContext) {
    let pending_echo: Arc<Mutex<Vec<(String, ardia_shell::Responder)>>> =
        Arc::new(Mutex::new(Vec::new()));
    let pending_gate: Arc<Mutex<Vec<ardia_shell::Responder>>> = Arc::new(Mutex::new(Vec::new()));
    let module_echo = pending_echo.clone();
    let module_gate = pending_gate.clone();
    let host_module = HostModule::new("ardia/async_test")
        .async_fn(
            "echo",
            Signature::new().param("value", "string").returns("string"),
            move |args, responder| {
                let value = args
                    .first()
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                module_echo.lock().push((value, responder));
            },
        )
        .async_fn(
            "gate",
            Signature::new().returns("string"),
            move |_args, responder| {
                module_gate.lock().push(responder);
            },
        )
        .event("status", "string");

    struct ProbeWidget {
        emitters: Arc<Mutex<std::collections::HashMap<String, WidgetEmitter>>>,
    }
    impl NativeWidget for ProbeWidget {
        fn props_type(&self) -> &str {
            "{ name?: string; value?: string }"
        }
        fn events(&self) -> &[(&'static str, &'static str)] {
            &[("change", "string"), ("submit", "string")]
        }
        fn render(
            &self,
            cx: WidgetContext<'_>,
            _: &mut gpui::Window,
            _: &mut gpui::App,
        ) -> gpui::AnyElement {
            let name = cx.prop_str("name").unwrap_or("default").to_owned();
            self.emitters.lock().insert(name, cx.emitter);
            div().into_any_element()
        }
    }

    let emitters: Arc<Mutex<std::collections::HashMap<String, WidgetEmitter>>> =
        Arc::new(Mutex::new(std::collections::HashMap::new()));
    let mut widgets = NativeWidgetRegistry::new();
    widgets
        .register(
            "ProbeInput",
            Arc::new(ProbeWidget {
                emitters: emitters.clone(),
            }),
        )
        .unwrap();

    let source = r#"
import { ProbeInput } from "ardia/widgets";
import { echo, gate, status } from "ardia/async_test";
export default function App(_props: {}, cx: any) {
  const [draft, setDraft] = cx.useState({ text: "" });
  const [label, setLabel] = cx.useState("");
  const [derived, setDerived] = cx.useState("a");
  const shared = cx.useRef(null);
  if (!shared.current) {
    const p = gate();
    p.then(() => setLabel("a"));
    shared.current = p;
    status.on((next: string) => setLabel(next));
  }
  return (
    <div class="flex flex-col size-full">
      <ProbeInput
        name="draft"
        value={draft.text}
        onChange={async (next: string) => {
          if (next === "a") {
            await shared.current;
            setDraft({ text: next });
            return;
          }
          const answered = await echo(next);
          setDraft({ text: answered });
        }}
        onSubmit={(mode: string) => {
          if (mode === "bounce") {
            setDraft({ text: "x" });
            setDraft({ text: "" });
          } else {
            setDraft({ text: "" });
          }
        }}
      />
      <ProbeInput
        name="derived"
        value={derived.toUpperCase()}
        onSubmit={() => {
          setDerived("a");
        }}
      />
      <div>{label}</div>
    </div>
  );
}
"#;
    let runtime = spawn(
        config(&[("async_input.tsx", source)])
            .host_module(host_module)
            .widgets(Arc::new(widgets)),
    );
    let status_emitter = runtime
        .emitter("ardia/async_test", "status")
        .expect("status event registered");
    let (view, mut cx) = open(app, &runtime, MountSpec::new("async_input.tsx"));
    cx.run_until_parked();

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while pending_gate.lock().is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "render-started gate call started"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let respond_gate = pending_gate.lock().remove(0);

    let captured = emitters
        .lock()
        .get("draft")
        .cloned()
        .expect("draft widget captured emitter");
    let seq_a = captured
        .emit_seq("change", &json!("a"))
        .expect("change a queued");
    let seq_ab = captured
        .emit_seq("change", &json!("ab"))
        .expect("change ab queued");
    assert!(seq_ab > seq_a);

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while pending_echo.lock().is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "echo call for ab started"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let (arg_ab, respond_ab) = pending_echo.lock().remove(0);
    assert_eq!(arg_ab, "ab");

    respond_ab.resolve(json!("ab"));
    wait_for(&view, &mut cx, "ab settles first", |view| {
        view.snapshot().is_some_and(|snap| {
            snap.nodes.iter().any(|node| match &node.kind {
                NodeKind::Widget(w) => w.props.get("value") == Some(&json!("ab")),
                _ => false,
            })
        })
    });
    let origin_at = |snap: &ardia_shell::Snapshot, idx: usize| {
        snap.nodes
            .iter()
            .filter_map(|node| match &node.kind {
                NodeKind::Widget(w) => Some(w.value_origin),
                _ => None,
            })
            .nth(idx)
            .unwrap()
    };
    let snap_ab = snapshot(&view, &mut cx).unwrap();
    assert_eq!(
        origin_at(&snap_ab, 0),
        seq_ab,
        "native await resumption preserves seq_ab"
    );

    respond_gate.resolve(json!("go"));
    wait_for(
        &view,
        &mut cx,
        "render-started promise settles stale a and label in one turn",
        |view| {
            view.snapshot().is_some_and(|snap| {
                snap.nodes.iter().any(|node| match &node.kind {
                    NodeKind::Widget(w) => w.props.get("value") == Some(&json!("a")),
                    _ => false,
                }) && texts(snap).iter().any(|item| item == "a")
            })
        },
    );
    let snap_a = snapshot(&view, &mut cx).unwrap();
    assert_eq!(
        origin_at(&snap_a, 0),
        seq_a,
        "awaiting a render-started promise keeps seq_a even when an unrelated hook also starts empty and updates to the same string in the same turn"
    );

    assert!(status_emitter.emit(&json!("synced")));
    wait_for_text(&view, &mut cx, "synced");
    let snap_after = snapshot(&view, &mut cx).unwrap();
    assert_eq!(
        origin_at(&snap_after, 0),
        seq_a,
        "an unrelated subsequent render preserves the widget's value_origin"
    );

    let draft_emitter = emitters.lock().get("draft").cloned().unwrap();
    let seq_sub1 = draft_emitter
        .emit_seq("submit", &json!("clear"))
        .expect("first submit queued");
    wait_for(&view, &mut cx, "first submit clears draft", |view| {
        view.snapshot().is_some_and(|snap| {
            snap.nodes.iter().any(|node| match &node.kind {
                NodeKind::Widget(w) => {
                    w.props.get("value") == Some(&json!("")) && w.value_origin == seq_sub1
                }
                _ => false,
            })
        })
    });

    let draft_emitter = emitters.lock().get("draft").cloned().unwrap();
    let seq_sub2 = draft_emitter
        .emit_seq("submit", &json!("bounce"))
        .expect("second submit queued");
    assert!(seq_sub2 > seq_sub1);
    wait_for(
        &view,
        &mut cx,
        "second submit updates value_origin even when rendered value stays empty",
        |view| {
            view.snapshot().is_some_and(|snap| {
                snap.nodes.iter().any(|node| match &node.kind {
                    NodeKind::Widget(w) => {
                        w.props.get("value") == Some(&json!("")) && w.value_origin == seq_sub2
                    }
                    _ => false,
                })
            })
        },
    );

    let derived_emitter = emitters.lock().get("derived").cloned().unwrap();
    let seq_derived = derived_emitter
        .emit_seq("submit", &json!("reset"))
        .expect("derived submit queued");
    wait_for(
        &view,
        &mut cx,
        "equal-state setter updates value_origin even for derived uppercase values",
        |view| {
            view.snapshot()
                .is_some_and(|snap| origin_at(snap, 1) == seq_derived)
        },
    );
}

#[gpui::test]
fn cross_field_writes_external_same_value_resets_and_thenables_preserve_origin(
    app: &mut TestAppContext,
) {
    let pending_gate: Arc<Mutex<Vec<ardia_shell::Responder>>> = Arc::new(Mutex::new(Vec::new()));
    let module_gate = pending_gate.clone();
    let host_module = HostModule::new("ardia/origin_probe")
        .async_fn(
            "gate",
            Signature::new().returns("string"),
            move |_args, responder| {
                module_gate.lock().push(responder);
            },
        )
        .event("reset", "string");

    struct ProbeWidget {
        emitters: Arc<Mutex<std::collections::HashMap<String, WidgetEmitter>>>,
    }
    impl NativeWidget for ProbeWidget {
        fn props_type(&self) -> &str {
            "{ name?: string; value?: string }"
        }
        fn events(&self) -> &[(&'static str, &'static str)] {
            &[("change", "string")]
        }
        fn render(
            &self,
            cx: WidgetContext<'_>,
            _: &mut gpui::Window,
            _: &mut gpui::App,
        ) -> gpui::AnyElement {
            let name = cx.prop_str("name").unwrap_or("default").to_owned();
            self.emitters.lock().insert(name, cx.emitter);
            div().into_any_element()
        }
    }

    let emitters: Arc<Mutex<std::collections::HashMap<String, WidgetEmitter>>> =
        Arc::new(Mutex::new(std::collections::HashMap::new()));
    let mut widgets = NativeWidgetRegistry::new();
    widgets
        .register(
            "ProbeInput",
            Arc::new(ProbeWidget {
                emitters: emitters.clone(),
            }),
        )
        .unwrap();

    let source = r#"
import { ProbeInput } from "ardia/widgets";
import { gate, reset } from "ardia/origin_probe";
export default function App(_props: {}, cx: any) {
  const [draft, setDraft] = cx.useState("");
  const [statusNote, setStatusNote] = cx.useState("");
  const [thenDraft, setThenDraft] = cx.useState("");
  const [objDraft, setObjDraft] = cx.useState({ items: [{ v: "" }] });
  const [objStatus, setObjStatus] = cx.useState("");
  const shared = cx.useRef(null);
  const statusGate = cx.useRef(null);
  const objGate = cx.useRef(null);
  const bound = cx.useRef(false);
  if (!bound.current) {
    bound.current = true;
    shared.current = gate();
    statusGate.current = gate();
    objGate.current = gate();
    reset.on((next: string) => setDraft(next));
  }
  return (
    <div class="flex flex-col size-full">
      <ProbeInput
        name="primary"
        value={draft}
        onChange={async (next: string) => {
          if (next === "prime") {
            setDraft("seed");
            setStatusNote("seeded");
            return;
          }
          if (next === "old-status") {
            await statusGate.current;
            await Promise.resolve();
            setStatusNote("checked-old");
            return;
          }
          if (next === "fresh-draft") {
            await statusGate.current;
            setDraft("fresh-draft");
            return;
          }
          await shared.current;
          setDraft(next);
        }}
      />
      <ProbeInput
        name="secondary"
        value={draft}
        onChange={async (next: string) => {
          await shared.current;
          await Promise.resolve();
          setDraft(next);
        }}
      />
      <ProbeInput
        name="thenable"
        value={thenDraft}
        onChange={async (next: string) => ({
          then(resolve: any) {
            resolve({
              get then() {
                return (resolveInner: any) => {
                  setThenDraft(next);
                  resolveInner();
                };
              },
            });
          },
        })}
      />
      <ProbeInput
        name="objectDraft"
        value={objDraft.items[0].v}
        onChange={async (next: string) => {
          if (next === "prime-obj") {
            setObjDraft({ items: [{ v: "seed-obj" }] });
            setObjStatus("seed-obj-status");
            return;
          }
          await objGate.current;
          if (next === "old-obj") {
            const items = Array.from({ length: 65 }, (_, i) => ({ v: i === 0 ? "same" : "x" + i }));
            const payload: any = { items };
            Object.defineProperty(payload, "boom", {
              enumerable: true,
              get() {
                throw new Error("unused-getter-boom");
              },
            });
            setObjDraft(payload);
            return;
          }
          if (next === "new-obj-status") {
            setObjStatus("same");
          }
        }}
      />
      <div>{statusNote}</div>
      <div>{objStatus}</div>
    </div>
  );
}
"#;
    let runtime = spawn(
        config(&[("origin_probe.tsx", source)])
            .host_module(host_module)
            .widgets(Arc::new(widgets)),
    );
    let reset_emitter = runtime
        .emitter("ardia/origin_probe", "reset")
        .expect("reset event registered");
    let (view, mut cx) = open(app, &runtime, MountSpec::new("origin_probe.tsx"));
    cx.run_until_parked();

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while pending_gate.lock().len() < 3 {
        assert!(std::time::Instant::now() < deadline, "gate calls started");
        std::thread::sleep(Duration::from_millis(5));
    }
    let respond_gate = pending_gate.lock().remove(0);
    let respond_status_gate = pending_gate.lock().remove(0);
    let respond_obj_gate = pending_gate.lock().remove(0);

    let origin_named = |snap: &ardia_shell::Snapshot, name: &str| {
        snap.nodes
            .iter()
            .find_map(|node| match &node.kind {
                NodeKind::Widget(w) if w.props.get("name") == Some(&json!(name)) => {
                    Some((w.props.get("value").cloned(), w.value_origin))
                }
                _ => None,
            })
            .unwrap()
    };

    let primary = emitters.lock().get("primary").cloned().unwrap();
    let _ = primary.emit_seq("change", &json!("prime")).unwrap();
    wait_for(&view, &mut cx, "primary primed", |view| {
        view.snapshot()
            .is_some_and(|snap| origin_named(snap, "primary").0 == Some(json!("seed")))
    });

    let secondary = emitters.lock().get("secondary").cloned().unwrap();
    let seq_older = secondary.emit_seq("change", &json!("stale")).unwrap();
    let primary = emitters.lock().get("primary").cloned().unwrap();
    let seq_newer = primary.emit_seq("change", &json!("fresh")).unwrap();
    assert!(seq_newer > seq_older);
    let _ = runtime.barrier(Duration::from_secs(5));

    respond_gate.resolve(json!("go"));
    wait_for(
        &view,
        &mut cx,
        "gate resolves newer primary write then older secondary overwrite in one turn",
        |view| {
            view.snapshot()
                .is_some_and(|snap| origin_named(snap, "primary").0 == Some(json!("stale")))
        },
    );
    let snap = snapshot(&view, &mut cx).unwrap();
    let (val, orig) = origin_named(&snap, "primary");
    assert_eq!(val, Some(json!("stale")));
    assert_eq!(
        orig, seq_older,
        "cross-field stale overwrite keeps older seq"
    );

    let current_val = val.unwrap().as_str().unwrap().to_owned();
    assert!(reset_emitter.emit(&json!(current_val)));
    wait_for(
        &view,
        &mut cx,
        "external reset to same value clears origin to 0",
        |view| {
            view.snapshot()
                .is_some_and(|snap| origin_named(snap, "primary").1 == 0)
        },
    );

    let thenable = emitters.lock().get("thenable").cloned().unwrap();
    let seq_then = thenable.emit_seq("change", &json!("t1")).unwrap();
    wait_for(
        &view,
        &mut cx,
        "async handler returning nested thenables preserves event seq",
        |view| {
            view.snapshot()
                .is_some_and(|snap| origin_named(snap, "thenable") == (Some(json!("t1")), seq_then))
        },
    );

    let primary = emitters.lock().get("primary").cloned().unwrap();
    let seq_old_status = primary.emit_seq("change", &json!("old-status")).unwrap();
    let seq_fresh_draft = primary.emit_seq("change", &json!("fresh-draft")).unwrap();
    assert!(seq_fresh_draft > seq_old_status);
    let _ = runtime.barrier(Duration::from_secs(5));
    respond_status_gate.resolve(json!("go"));
    wait_for(
        &view,
        &mut cx,
        "older status hook on same input does not downgrade newer draft seq",
        |view| {
            view.snapshot().is_some_and(|snap| {
                origin_named(snap, "primary") == (Some(json!("fresh-draft")), seq_fresh_draft)
                    && texts(snap).iter().any(|t| t == "checked-old")
            })
        },
    );

    let obj_emitter = emitters.lock().get("objectDraft").cloned().unwrap();
    let _ = obj_emitter.emit_seq("change", &json!("prime-obj")).unwrap();
    wait_for(&view, &mut cx, "objectDraft primed", |view| {
        view.snapshot()
            .is_some_and(|snap| origin_named(snap, "objectDraft").0 == Some(json!("seed-obj")))
    });

    let obj_emitter = emitters.lock().get("objectDraft").cloned().unwrap();
    let seq_old_obj = obj_emitter.emit_seq("change", &json!("old-obj")).unwrap();
    let seq_new_obj_status = obj_emitter
        .emit_seq("change", &json!("new-obj-status"))
        .unwrap();
    assert!(seq_new_obj_status > seq_old_obj);
    let _ = runtime.barrier(Duration::from_secs(5));

    respond_obj_gate.resolve(json!("go"));
    wait_for(
        &view,
        &mut cx,
        "object draft keeps older seq despite matching status string and ignores throwing getter",
        |view| {
            view.snapshot().is_some_and(|snap| {
                origin_named(snap, "objectDraft") == (Some(json!("same")), seq_old_obj)
                    && texts(snap).iter().any(|t| t == "same")
            })
        },
    );
}

#[gpui::test]
fn async_generator_unwraps_yielded_promises_and_routes_rejections_into_catch(
    app: &mut TestAppContext,
) {
    let source = r#"
export default function App(_props: {}, cx: any) {
  const [out, setOut] = cx.useState("idle");
  const [thenableState, setThenableState] = cx.useState("waiting");
  const started = cx.useRef(false);
  if (!started.current) {
    started.current = true;
    async function* rows() {
      yield Promise.resolve("row");
      yield* [1, Promise.resolve(2)];
      yield 3;
      try {
        yield Promise.reject(new Error("boom"));
      } catch (err: any) {
        yield Promise.resolve("caught:" + err.message);
      }
      return Promise.resolve("done");
    }
    async function* stoppable() {
      yield* [1, 2];
      yield 3;
    }
    (async () => {
      const seen: string[] = [];
      const iter = rows();
      for (;;) {
        const step = await iter.next();
        if (step.done) {
          seen.push(String(step.value));
          break;
        }
        seen.push(String(step.value));
      }
      for await (const item of [Promise.resolve("p1"), Promise.resolve("p2")]) {
        seen.push(String(item));
      }
      const s = stoppable();
      const first = await s.next();
      const stopped = await s.return("stop");
      seen.push(`ret:${first.value}:${stopped.value}:${stopped.done}`);
      let primErr = "none";
      try {
        const badIterable = { [Symbol.iterator]() { return { next() { return 42 as any; } }; } };
        for await (const _x of badIterable as any) {}
      } catch (err: any) {
        primErr = err.name;
      }
      seen.push(`prim:${primErr}`);
      let returnCalls = 0;
      const badReturnIterable = {
        [Symbol.iterator]() {
          return {
            next() { return { value: 1, done: false }; },
            return() {
              returnCalls += 1;
              return { value: Promise.reject(new Error("ret-fail")), done: true };
            },
          };
        },
      };
      let retRejected = false;
      try {
        for await (const _x of badReturnIterable as any) {
          break;
        }
      } catch {
        retRejected = true;
      }
      seen.push(`clean:${returnCalls}:${retRejected}`);
      async function* recoverableReturn() {
        try {
          yield "start";
        } catch (err: any) {
          yield "recovered:" + err.message;
        }
      }
      const rr = recoverableReturn();
      await rr.next();
      const recStep = await rr.return(Promise.reject(new Error("ret-err")));
      seen.push(`recret:${recStep.value}:${recStep.done}`);
      let closeOnThrow = 0;
      async function* delegateSync() {
        yield* ({
          [Symbol.iterator]() {
            return {
              next() {
                const fnRes: any = () => {};
                fnRes.value = "fn-ok";
                fnRes.done = false;
                return fnRes;
              },
              return() {
                closeOnThrow += 1;
                return { value: undefined, done: true };
              },
            };
          },
        } as any);
      }
      const ds = delegateSync();
      const fnItem = await ds.next();
      let throwErr = "none";
      try {
        await ds.throw(new Error("boom"));
      } catch (err: any) {
        throwErr = err.name;
      }
      seen.push(`fn:${fnItem.value}:throw:${throwErr}:${closeOnThrow}`);
      let getterCaught = "none";
      try {
        await Promise.resolve();
        await {
          get then() {
            throw new Error("getter-boom");
          },
        };
      } catch (err: any) {
        getterCaught = err.message;
      }
      seen.push(`getter:${getterCaught}`);
      const custom = {
        [Symbol.asyncIterator]() {
          let n = 0;
          return {
            next() {
              n += 1;
              return Promise.resolve(
                n < 2 ? { value: Promise.resolve("p"), done: false } : { value: "end", done: true },
              );
            },
          };
        },
      };
      async function* passOn() {
        yield* custom as any;
      }
      const passed = await passOn().next();
      seen.push(`deleg:${passed.value instanceof Promise ? "promise" : passed.value}`);
      let fake = "none";
      try {
        await Object.create(Promise.prototype);
      } catch (err: any) {
        fake = err.name;
      }
      let nestedFake = "none";
      try {
        await {
          then(resolve: any) {
            resolve(Object.create(Promise.prototype));
          },
        };
      } catch (err: any) {
        nestedFake = err.name;
      }
      seen.push(`fake:${fake}:${nestedFake}`);
      let rejNext = "none";
      async function* delegateRejNext() {
        yield* ({
          [Symbol.asyncIterator]() {
            return {
              next() {
                return Promise.reject(new Error("orig-next-err"));
              },
              get return() {
                throw new Error("return-getter-boom");
              },
            };
          },
        } as any);
      }
      try {
        await delegateRejNext().next();
      } catch (err: any) {
        rejNext = err.message;
      }
      seen.push(`rejnext:${rejNext}`);
      let awaitedReturn = false;
      async function* delegateThrowNoThrow() {
        yield* ({
          [Symbol.asyncIterator]() {
            return {
              next() {
                return Promise.resolve({ value: "v1", done: false });
              },
              async return() {
                await Promise.resolve();
                awaitedReturn = true;
                return { value: undefined, done: true };
              },
            };
          },
        } as any);
      }
      const dnt = delegateThrowNoThrow();
      await dnt.next();
      let dntErr = "none";
      try {
        await dnt.throw(new Error("ignored"));
      } catch (err: any) {
        dntErr = err.name;
      }
      seen.push(`dnt:${awaitedReturn}:${dntErr}`);
      let thenReads = 0;
      const nonCallableThen = {
        tag: "plain",
        get then() {
          thenReads += 1;
          if (thenReads === 1) return 123;
          return (resolve: any) => resolve("flipped");
        },
      };
      const returnedPlain = await (async () => nonCallableThen)();
      seen.push(`thenreads:${thenReads}:${returnedPlain === nonCallableThen}`);
      const closeOrder: string[] = [];
      try {
        for await (const _x of ({
          [Symbol.iterator]() {
            return {
              next() {
                return {
                  done: false,
                  value: {
                    then(_res: any, rej: any) {
                      closeOrder.push("before");
                      rej(new Error("stop"));
                      closeOrder.push("after");
                    },
                  },
                };
              },
              return() {
                closeOrder.push("return");
                return { done: true, value: undefined };
              },
            };
          },
        } as any)) {
        }
      } catch {}
      seen.push(`order:${closeOrder.join(">")}`);
      let proxyReads = 0;
      const flippingProxy = new Proxy(
        {},
        {
          get(target: any, prop: PropertyKey, receiver: any) {
            if (prop === "then") {
              proxyReads += 1;
              if (proxyReads === 1) return 123;
              return (resolve: any) => resolve("flipped");
            }
            return Reflect.get(target, prop, receiver);
          },
        },
      );
      const returnedProxy = await (async () => flippingProxy)();
      seen.push(`proxy:${proxyReads}:${returnedProxy === flippingProxy}`);
      const customProto = Object.create(Promise.prototype);
      customProto.then = (resolve: any) => resolve("custom-proto");
      const protoVal = await customProto;
      const rev = Proxy.revocable({}, {});
      rev.revoke();
      let revErr = "none";
      try {
        await {
          then(resolve: any) {
            resolve(rev.proxy);
          },
        };
      } catch (err: any) {
        revErr = err.name;
      }
      const tickOrder: string[] = [];
      const pTick = Promise.resolve();
      const afterAwait = (async () => {
        await pTick;
        tickOrder.push("await");
      })();
      pTick.then(() => {
        tickOrder.push("then");
      });
      await afterAwait;
      await Promise.resolve();
      let ctorErr = "none";
      try {
        await Promise.resolve();
        const badCtor = Promise.resolve("ok");
        Object.defineProperty(badCtor, "constructor", {
          get() {
            throw new Error("ctor-boom");
          },
        });
        await badCtor;
      } catch (err: any) {
        ctorErr = err.message;
      }
      class UpperPromise extends Promise<any> {
        then(onFulfilled?: any, onRejected?: any) {
          return super.then(
            onFulfilled ? (v: any) => onFulfilled(String(v).toUpperCase()) : onFulfilled,
            onRejected,
          );
        }
      }
      const subDirect = await new UpperPromise((r) => r("hi"));
      const subNested = await { then: (r: any) => r(new UpperPromise((r2) => r2("yo"))) };
      let ctorCount = 0;
      const onceCtor = Promise.resolve("once-ok");
      Object.defineProperty(onceCtor, "constructor", {
        get() {
          ctorCount += 1;
          if (ctorCount === 1) return Promise;
          throw new Error("second-ctor-read");
        },
      });
      const nestedOnceCtor = await { then: (r: any) => r(onceCtor) };
      let nestedProxyReads = 0;
      let nestedProxyCalls = 0;
      const nestedFlipProxy = new Proxy(
        { tag: "nested" },
        {
          get(target: any, prop: PropertyKey, receiver: any) {
            if (prop === "then") {
              nestedProxyReads += 1;
              if (nestedProxyReads === 1) return 123;
              return (resolve: any) => {
                nestedProxyCalls += 1;
                resolve("flipped");
              };
            }
            return Reflect.get(target, prop, receiver);
          },
        },
      );
      const nestedProxyGot = await { then: (r: any) => r(Promise.resolve(nestedFlipProxy)) };
      seen.push(`brand:${protoVal}:${revErr}:${tickOrder.join(">")}:${ctorErr}:${subDirect}:${subNested}:${nestedOnceCtor}:${nestedProxyGot === nestedFlipProxy}:${nestedProxyReads}:${nestedProxyCalls}`);
      setOut(seen.join("|"));
    })();
  }
  const [dispatchReads, setDispatchReads] = cx.useState("");
  const dispatchStep = cx.useRef(0);
  const makeFlipProxy = (tag: string, counter: { reads: number; calls: number }) =>
    new Proxy(
      { tag },
      {
        get(target: any, prop: PropertyKey, receiver: any) {
          if (prop === "then") {
            counter.reads += 1;
            if (counter.reads === 1) return 123;
            return (resolve: any) => {
              counter.calls += 1;
              resolve("flipped");
            };
          }
          return Reflect.get(target, prop, receiver);
        },
      },
    );
  class SubPromise extends Promise<any> {}
  return (
    <div
      class="size-full"
      onClick={() => {
        dispatchStep.current += 1;
        if (dispatchStep.current === 1) {
          return {
            then(resolve: any) {
              setThenableState("thenable-ok");
              resolve();
            },
          };
        }
        const c1 = { reads: 0, calls: 0 };
        const c2 = { reads: 0, calls: 0 };
        const afterDrain = (run: () => void) => {
          Promise.resolve()
            .then(() => Promise.resolve())
            .then(() => Promise.resolve())
            .then(() => Promise.resolve())
            .then(run);
        };
        if (dispatchStep.current === 2) {
          const p = Promise.resolve(makeFlipProxy("base", c1));
          afterDrain(() => setDispatchReads(`base:${c1.reads}:${c1.calls}`));
          return p;
        }
        const sp = SubPromise.resolve(makeFlipProxy("sub", c2));
        afterDrain(() => setDispatchReads(`sub:${c2.reads}:${c2.calls}`));
        return sp;
      }}
    >
      <div>{out}</div>
      <div>{thenableState}</div>
      <div>{dispatchReads}</div>
    </div>
  );
}
"#;
    let runtime = spawn(config(&[("async_gen.tsx", source)]));
    let (view, mut cx) = open(app, &runtime, MountSpec::new("async_gen.tsx"));
    wait_for_text(
        &view,
        &mut cx,
        "row|1|2|3|caught:boom|done|p1|p2|ret:1:stop:true|prim:TypeError|clean:1:true|recret:recovered:ret-err:false|fn:fn-ok:throw:TypeError:1|getter:getter-boom|deleg:promise|fake:TypeError:TypeError|rejnext:orig-next-err|dnt:true:TypeError|thenreads:1:true|order:before>after>return|proxy:1:true|brand:custom-proto:TypeError:await>then:ctor-boom:HI:YO:once-ok:true:1:0",
    );
    click_center(&mut cx);
    wait_for_text(&view, &mut cx, "thenable-ok");
    click_center(&mut cx);
    wait_for_text(&view, &mut cx, "base:1:0");
    click_center(&mut cx);
    wait_for_text(&view, &mut cx, "sub:1:0");
}
