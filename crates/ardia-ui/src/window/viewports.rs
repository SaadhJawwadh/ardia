use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ardia_state::TabId;
use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, NativeView, ParentElement, Pixels, SharedString, Styled, Window, div,
    prelude::*,
};

use crate::content::web_slot::PageSlots;

#[derive(Default)]
struct Mounts {
    declared: Vec<(TabId, f32)>,
    previous: Vec<(TabId, f32)>,
    views: HashMap<TabId, NativeView>,
    drawn: HashMap<TabId, AnyElement>,
    drawn_ids: HashSet<TabId>,
    allowed: HashSet<TabId>,
    taken: Vec<TabId>,
    background: Option<Hsla>,
    private: bool,
    bounds: HashMap<TabId, Measure>,
    measured: HashMap<TabId, Measure>,
    duplicates: u64,
    foreign: u64,
    capped: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Measure {
    laid_out: Bounds<Pixels>,
    shown: Bounds<Pixels>,
}

pub fn shown_part(bounds: Bounds<Pixels>, mask: Bounds<Pixels>) -> Bounds<Pixels> {
    bounds.intersect(&mask)
}

pub const MAX_VIEWPORTS_PER_WINDOW: usize = 16;
pub const MIN_AWAKE_EDGE: f32 = 1.0;

thread_local! {
    static MOUNTS: RefCell<HashMap<gpui::WindowId, Mounts>> = RefCell::new(HashMap::new());
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewportReport {
    pub mounted: Vec<TabId>,
    pub live: Vec<TabId>,
    pub duplicates: u64,
    pub foreign: u64,
    pub capped: u64,
}

pub fn on_screen(bounds: Option<Bounds<Pixels>>, viewport: gpui::Size<Pixels>) -> bool {
    let Some(bounds) = bounds else {
        return false;
    };
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    if !(width.is_finite() && height.is_finite())
        || width < MIN_AWAKE_EDGE
        || height < MIN_AWAKE_EDGE
    {
        return false;
    }
    let left = f32::from(bounds.origin.x);
    let top = f32::from(bounds.origin.y);
    left < f32::from(viewport.width)
        && top < f32::from(viewport.height)
        && left + width > 0.0
        && top + height > 0.0
}

pub(crate) fn awake(
    window: gpui::WindowId,
    mounted: &[TabId],
    viewport: gpui::Size<Pixels>,
) -> Vec<TabId> {
    mounted
        .iter()
        .filter(|tab| on_screen(shown(window, tab), viewport))
        .take(MAX_VIEWPORTS_PER_WINDOW)
        .cloned()
        .collect()
}

pub(crate) struct Frame {
    pub mounted: Vec<(TabId, f32)>,
    pub unmounted: Vec<TabId>,
}

pub(crate) fn begin_frame(
    window: gpui::WindowId,
    allowed: impl IntoIterator<Item = TabId>,
    taken: Vec<TabId>,
    background: Hsla,
    private: bool,
) -> Frame {
    MOUNTS.with_borrow_mut(|all| {
        let Some(mounts) = all.get_mut(&window) else {
            return Frame {
                mounted: Vec::new(),
                unmounted: Vec::new(),
            };
        };
        let next_allowed: HashSet<TabId> = allowed.into_iter().collect();
        let mut declared = std::mem::take(&mut mounts.declared);
        declared.retain(|(tab, _)| next_allowed.contains(tab));
        if !mounts.bounds.is_empty() {
            mounts.measured = std::mem::take(&mut mounts.bounds);
        }
        mounts
            .measured
            .retain(|tab, _| declared.iter().any(|(kept, _)| kept == tab));
        let unmounted = mounts
            .previous
            .iter()
            .filter(|(tab, _)| !declared.iter().any(|(kept, _)| kept == tab))
            .map(|(tab, _)| tab.clone())
            .collect();
        mounts.previous = declared;
        mounts.allowed = next_allowed;
        mounts.taken = taken;
        mounts.background = Some(background);
        mounts.private = private;
        mounts.drawn.clear();
        mounts.drawn_ids.clear();
        Frame {
            mounted: mounts.previous.clone(),
            unmounted,
        }
    })
}

pub(crate) fn idle(window: gpui::WindowId) -> bool {
    MOUNTS.with_borrow(|all| {
        all.get(&window)
            .is_none_or(|mounts| mounts.declared.is_empty() && mounts.previous.is_empty())
    })
}

pub(crate) fn open(window: gpui::WindowId) {
    MOUNTS.with_borrow_mut(|all| {
        all.entry(window).or_default();
    });
}

pub(crate) fn publish(window: gpui::WindowId, views: HashMap<TabId, NativeView>) {
    MOUNTS.with_borrow_mut(|all| {
        if let Some(mounts) = all.get_mut(&window) {
            mounts.views = views;
        }
    });
}

pub(crate) fn publish_drawn(window: gpui::WindowId, drawn: HashMap<TabId, AnyElement>) {
    MOUNTS.with_borrow_mut(|all| {
        if let Some(mounts) = all.get_mut(&window) {
            mounts.drawn_ids = drawn.keys().cloned().collect();
            mounts.drawn = drawn;
        }
    });
}

fn measure(window: gpui::WindowId, tab: &TabId) -> Option<Measure> {
    MOUNTS.with_borrow(|all| {
        let mounts = all.get(&window)?;
        mounts
            .measured
            .get(tab)
            .or_else(|| mounts.bounds.get(tab))
            .copied()
    })
}

pub(crate) fn measured(window: gpui::WindowId, tab: &TabId) -> Option<Bounds<Pixels>> {
    measure(window, tab).map(|measure| measure.laid_out)
}

fn shown(window: gpui::WindowId, tab: &TabId) -> Option<Bounds<Pixels>> {
    measure(window, tab).map(|measure| measure.shown)
}

fn record_bounds(
    window: gpui::WindowId,
    tab: &TabId,
    laid_out: Bounds<Pixels>,
    mask: Bounds<Pixels>,
) -> bool {
    MOUNTS.with_borrow_mut(|all| {
        let Some(mounts) = all.get_mut(&window) else {
            return false;
        };
        let measure = Measure {
            laid_out,
            shown: shown_part(laid_out, mask),
        };
        let moved = mounts
            .measured
            .get(tab)
            .is_none_or(|known| *known != measure);
        mounts.bounds.insert(tab.clone(), measure);
        moved
    })
}

fn redeclare(window: gpui::WindowId, tab: &TabId, radius: f32) {
    MOUNTS.with_borrow_mut(|all| {
        if let Some(mounts) = all.get_mut(&window)
            && mounts.allowed.contains(tab)
            && mounts.declared.len() < MAX_VIEWPORTS_PER_WINDOW
            && !mounts.declared.iter().any(|(kept, _)| kept == tab)
        {
            mounts.declared.push((tab.clone(), radius));
        }
    });
}

pub(crate) fn lost_since_begin(window: gpui::WindowId) -> bool {
    MOUNTS.with_borrow(|all| {
        all.get(&window).is_some_and(|mounts| {
            mounts
                .previous
                .iter()
                .any(|(tab, _)| !mounts.declared.iter().any(|(kept, _)| kept == tab))
        })
    })
}

pub(crate) fn sweep() -> impl IntoElement {
    gpui::canvas(
        |_, window, cx| {
            let id = window.window_handle().window_id();
            if lost_since_begin(id) {
                ardia_telemetry::counts::count("tab_viewports_swept_after_layout");
                window.defer(cx, |window, _| window.refresh());
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_0()
}

pub(crate) fn forget(window: gpui::WindowId) {
    MOUNTS.with_borrow_mut(|all| all.remove(&window));
}

pub fn report(window: gpui::WindowId) -> ViewportReport {
    MOUNTS.with_borrow(|all| {
        all.get(&window)
            .map(|mounts| ViewportReport {
                mounted: mounts.previous.iter().map(|(tab, _)| tab.clone()).collect(),
                live: mounts
                    .previous
                    .iter()
                    .filter(|(tab, _)| {
                        mounts.views.contains_key(tab) || mounts.drawn_ids.contains(tab)
                    })
                    .map(|(tab, _)| tab.clone())
                    .collect(),
                duplicates: mounts.duplicates,
                foreign: mounts.foreign,
                capped: mounts.capped,
            })
            .unwrap_or_default()
    })
}

enum Placement {
    Live {
        view: Option<NativeView>,
        drawn: Option<AnyElement>,
        fresh: bool,
        background: Option<Hsla>,
    },
    Duplicate,
    Foreign,
    Capped,
}

fn place(window: gpui::WindowId, tab: &TabId, radius: f32) -> Placement {
    MOUNTS.with_borrow_mut(|all| {
        let Some(mounts) = all.get_mut(&window) else {
            return Placement::Foreign;
        };
        if mounts.private || !mounts.allowed.contains(tab) {
            mounts.foreign += 1;
            return Placement::Foreign;
        }
        if mounts.taken.contains(tab) || mounts.declared.iter().any(|(mounted, _)| mounted == tab) {
            mounts.duplicates += 1;
            return Placement::Duplicate;
        }
        if mounts.declared.len() >= MAX_VIEWPORTS_PER_WINDOW {
            if mounts.capped == 0 {
                ardia_telemetry::counts::count("tab_viewports_capped");
            }
            mounts.capped += 1;
            return Placement::Capped;
        }
        mounts.declared.push((tab.clone(), radius));
        Placement::Live {
            view: mounts.views.get(tab).cloned(),
            drawn: mounts.drawn.remove(tab),
            fresh: !mounts.previous.iter().any(|(mounted, _)| mounted == tab),
            background: mounts.background,
        }
    })
}

pub struct TabViewport {
    tab: TabId,
    radius: f32,
    child: Option<AnyElement>,
    live: bool,
    pane: Option<gpui::EntityId>,
    parts: Vec<gpui::EntityId>,
}

pub fn tab_viewport(tab: TabId) -> TabViewport {
    TabViewport {
        tab,
        radius: 0.0,
        child: None,
        live: false,
        pane: crate::window::panes::drawing_pane(),
        parts: crate::window::parts::enclosing_parts(),
    }
}

impl TabViewport {
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = if radius.is_finite() {
            radius.clamp(0.0, 64.0)
        } else {
            0.0
        };
        self
    }

    fn keep_across_reuse(&self, window: gpui::WindowId) {
        crate::window::panes::note_hole_in(self.pane);
        crate::window::parts::note_hole_in(&self.parts);
        let tab = self.tab.clone();
        let radius = self.radius;
        crate::window::parts::on_reuse(|| {
            Rc::new(move |_: &mut Window, _: &mut App| redeclare(window, &tab, radius))
        });
    }

    fn build(&mut self, window: &mut Window) -> AnyElement {
        let id = window.window_handle().window_id();
        let placement = place(id, &self.tab, self.radius);
        self.live = matches!(placement, Placement::Live { .. });
        if self.live {
            self.keep_across_reuse(id);
        }
        let kind = match placement {
            Placement::Live { .. } => "tab-viewport",
            Placement::Duplicate => "tab-viewport-duplicate",
            Placement::Foreign => "tab-viewport-unavailable",
            Placement::Capped => "tab-viewport-capped",
        };
        let selector = format!("{kind}:{}", self.tab);
        let shell = div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector)
            .size_full()
            .relative()
            .overflow_hidden()
            .rounded(crate::scale::px(self.radius));
        match placement {
            Placement::Live {
                view,
                drawn,
                fresh,
                background,
            } => {
                if fresh {
                    window.request_animation_frame();
                }
                let shell = shell.when_some(background, |shell, fill| shell.bg(fill));
                match drawn {
                    Some(drawn) => shell.child(drawn).into_any_element(),
                    None => shell
                        .when_some(PageSlots::current(window), |shell, slots| {
                            shell.child(slots.measure(&self.tab))
                        })
                        .when_some(view, |shell, view| {
                            shell.child(div().size_full().child(view))
                        })
                        .into_any_element(),
                }
            }
            Placement::Duplicate | Placement::Foreign | Placement::Capped => {
                shell.into_any_element()
            }
        }
    }
}

impl Element for TabViewport {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut element = self.build(window);
        let layout = element.request_layout(window, cx);
        self.child = Some(element);
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if self.live
            && record_bounds(
                window.window_handle().window_id(),
                &self.tab,
                bounds,
                window.content_mask().bounds,
            )
        {
            window.defer(cx, |window, _| window.refresh());
        }
        if let Some(child) = self.child.as_mut() {
            child.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(child) = self.child.as_mut() {
            child.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Size, point, px, size};

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Option<Bounds<Pixels>> {
        Some(Bounds::new(point(px(x), px(y)), size(px(w), px(h))))
    }

    #[test]
    fn only_non_empty_bounds_on_screen_keep_a_tab_awake() {
        let screen: Size<Pixels> = size(px(800.), px(600.));
        assert!(on_screen(bounds(10., 10., 300., 200.), screen));
        assert!(on_screen(bounds(-100., -100., 150., 150.), screen));
        assert!(!on_screen(None, screen));
        assert!(!on_screen(bounds(10., 10., 0., 200.), screen));
        assert!(!on_screen(bounds(10., 10., 300., 0.5), screen));
        assert!(!on_screen(bounds(900., 10., 300., 200.), screen));
        assert!(!on_screen(bounds(10., -500., 300., 200.), screen));
        assert!(!on_screen(bounds(f32::NAN, 0., 10., 10.), screen));
    }

    #[test]
    fn a_window_mounts_at_most_the_cap_of_viewports() {
        let window = gpui::WindowId::from(7_000_001);
        let tabs: Vec<TabId> = (0..MAX_VIEWPORTS_PER_WINDOW + 4)
            .map(|n| TabId::new(format!("cap-{n}")))
            .collect();
        open(window);
        begin_frame(window, tabs.clone(), Vec::new(), gpui::black(), false);
        let placed: Vec<bool> = tabs
            .iter()
            .map(|tab| matches!(place(window, tab, 0.), Placement::Live { .. }))
            .collect();
        assert_eq!(
            placed.iter().filter(|live| **live).count(),
            MAX_VIEWPORTS_PER_WINDOW
        );
        assert!(placed[..MAX_VIEWPORTS_PER_WINDOW].iter().all(|live| *live));
        let frame = begin_frame(window, tabs.clone(), Vec::new(), gpui::black(), false);
        assert_eq!(frame.mounted.len(), MAX_VIEWPORTS_PER_WINDOW);
        let report = report(window);
        assert_eq!(report.capped, 4);
        for tab in &tabs[..MAX_VIEWPORTS_PER_WINDOW] {
            let _ = place(window, tab, 0.);
        }
        redeclare(window, &tabs[MAX_VIEWPORTS_PER_WINDOW + 1], 0.);
        let after = begin_frame(window, tabs, Vec::new(), gpui::black(), false);
        assert_eq!(
            after.mounted.len(),
            MAX_VIEWPORTS_PER_WINDOW,
            "a reused part can't grow past the cap"
        );
        forget(window);
    }

    #[test]
    fn awake_tabs_need_measured_on_screen_bounds() {
        let window = gpui::WindowId::from(7_000_002);
        let shown = TabId::new("shown");
        let hidden = TabId::new("hidden");
        open(window);
        begin_frame(
            window,
            vec![shown.clone(), hidden.clone()],
            Vec::new(),
            gpui::black(),
            false,
        );
        let _ = place(window, &shown, 0.);
        let _ = place(window, &hidden, 0.);
        let everywhere = bounds(0., 0., 800., 600.).unwrap();
        record_bounds(
            window,
            &shown,
            bounds(0., 0., 400., 300.).unwrap(),
            everywhere,
        );
        record_bounds(window, &hidden, bounds(0., 0., 0., 0.).unwrap(), everywhere);
        let screen = size(px(800.), px(600.));
        assert_eq!(awake(window, &[shown.clone(), hidden], screen), vec![shown]);
        forget(window);
    }

    #[test]
    fn a_viewport_scrolled_out_of_its_clip_sleeps_but_keeps_its_layout() {
        let window = gpui::WindowId::from(7_000_003);
        let clipped = TabId::new("clipped");
        let peeking = TabId::new("peeking");
        open(window);
        begin_frame(
            window,
            vec![clipped.clone(), peeking.clone()],
            Vec::new(),
            gpui::black(),
            false,
        );
        let _ = place(window, &clipped, 0.);
        let _ = place(window, &peeking, 0.);
        let scroller = bounds(0., 100., 400., 200.).unwrap();
        let below = bounds(0., 400., 400., 150.).unwrap();
        let half = bounds(0., 250., 400., 150.).unwrap();
        assert!(record_bounds(window, &clipped, below, scroller));
        assert!(record_bounds(window, &peeking, half, scroller));
        let screen = size(px(800.), px(600.));
        assert!(
            on_screen(Some(below), screen),
            "the window alone would keep it awake"
        );
        assert_eq!(
            awake(window, &[clipped.clone(), peeking.clone()], screen),
            vec![peeking],
            "only a viewport some of whose pixels the clip shows stays awake"
        );
        assert_eq!(
            measured(window, &clipped),
            Some(below),
            "layout keeps the full bounds"
        );
        let shown = shown_part(half, scroller);
        assert_eq!(f32::from(shown.size.height), 50.);
        assert!(!on_screen(Some(shown_part(below, scroller)), screen));
        forget(window);
    }

    #[test]
    fn place_caps_live_mounts_per_window() {
        let window = gpui::WindowId::from(9101u64);
        let tabs: Vec<TabId> = (0..(MAX_VIEWPORTS_PER_WINDOW + 4))
            .map(|ix| TabId::new(format!("tab-{ix}")))
            .collect();
        open(window);
        let _ = begin_frame(
            window,
            tabs.iter().cloned(),
            Vec::new(),
            gpui::hsla(0.0, 0.0, 0.0, 1.0),
            false,
        );
        let mut live = 0;
        let mut capped = 0;
        for tab in &tabs {
            match place(window, tab, 0.0) {
                Placement::Live { .. } => live += 1,
                Placement::Capped => capped += 1,
                Placement::Duplicate | Placement::Foreign => {
                    panic!("distinct allowed tabs should be live or capped")
                }
            }
        }
        assert_eq!(live, MAX_VIEWPORTS_PER_WINDOW);
        assert_eq!(capped, 4);
        let extra = TabId::new(format!("tab-{}", MAX_VIEWPORTS_PER_WINDOW + 1));
        redeclare(window, &extra, 0.0);
        let frame = begin_frame(
            window,
            tabs.iter().cloned(),
            Vec::new(),
            gpui::hsla(0.0, 0.0, 0.0, 1.0),
            false,
        );
        assert_eq!(frame.mounted.len(), MAX_VIEWPORTS_PER_WINDOW);
        assert_eq!(report(window).capped, 4);
        forget(window);
    }
}
