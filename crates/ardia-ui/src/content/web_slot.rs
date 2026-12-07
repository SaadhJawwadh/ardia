use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use crate::scale::px;
use ardia_engine::{PageHole, Rect};
use ardia_state::omnibox::url::display_url;
use ardia_state::tabs::Tab;
use ardia_state::{TabId, WindowId};
use gpui::{
    AnyElement, App, Bounds, FontWeight, IntoElement, NativeView, ParentElement, Pixels,
    SharedString, Styled, Window, canvas, div, prelude::*, relative,
};

use crate::look::Palette;
use crate::primitives::controls::spinner;
use crate::primitives::favicon::render_favicon;
use crate::window::chrome::{Chrome, tab_title};

#[derive(Default)]
struct Measured {
    frames: Vec<(TabId, Rect)>,
    holes: Vec<(usize, PageHole)>,
}

type Shared = Rc<RefCell<Measured>>;

thread_local! {
    static OPEN_SLOTS: RefCell<HashMap<gpui::WindowId, Shared>> = RefCell::new(HashMap::new());
}

#[derive(Clone, Default)]
pub(crate) struct PageSlots(Shared);

impl PageSlots {
    pub(crate) fn collect(
        host: &Arc<dyn crate::UiHost>,
        id: &WindowId,
        window: &Window,
        cx: &mut App,
    ) -> Option<Self> {
        if !host.tracks_page_slots() {
            return None;
        }
        let slots = Self::default();
        let taken = slots.clone();
        let window_id = window.window_handle().window_id();
        OPEN_SLOTS.with_borrow_mut(|open| open.insert(window_id, Rc::clone(&slots.0)));
        let host = Arc::clone(host);
        let id = id.clone();
        window.defer(cx, move |_, _| {
            OPEN_SLOTS.with_borrow_mut(|open| {
                if open
                    .get(&window_id)
                    .is_some_and(|open| Rc::ptr_eq(open, &taken.0))
                {
                    open.remove(&window_id);
                }
            });
            let measured = taken.0.take();
            let holes = holes_by_tab(&measured.frames, &measured.holes);
            host.page_slots(id, measured.frames, holes);
        });
        Some(slots)
    }

    pub(crate) fn current(window: &Window) -> Option<Self> {
        let window_id = window.window_handle().window_id();
        OPEN_SLOTS.with_borrow(|open| open.get(&window_id).cloned().map(PageSlots))
    }

    pub(crate) fn measure(&self, tab: &TabId) -> impl IntoElement {
        let measured = Rc::clone(&self.0);
        let tab = tab.clone();
        canvas(
            move |bounds, window, _| {
                let bounds = bounds.intersect(&window.content_mask().bounds);
                if let Some(frame) = device_frame(bounds, window.scale_factor()) {
                    measured.borrow_mut().frames.push((tab, frame));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PageBand {
    RightOf { left: Pixels, width: Pixels },
    LeftOf { left: Pixels },
}

pub(crate) fn band_beside(cover: crate::window::layout::Rect, trailing: bool) -> PageBand {
    if trailing {
        PageBand::LeftOf { left: px(cover.x) }
    } else {
        PageBand::RightOf {
            left: px(cover.x),
            width: px(cover.w),
        }
    }
}

pub(crate) const PAGE_CROP_WAIT: std::time::Duration = std::time::Duration::from_millis(200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CropWait {
    Shown,
    Waiting,
    GaveUp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PageCrop {
    band: Option<PageBand>,
    waiting_since: Option<std::time::Instant>,
}

impl PageCrop {
    pub(crate) fn band(&self) -> Option<PageBand> {
        self.band
    }

    pub(crate) fn update(
        &mut self,
        band: Option<PageBand>,
        placements_shown: bool,
        now: std::time::Instant,
    ) -> CropWait {
        if band != self.band {
            self.band = band;
            self.waiting_since = band.map(|_| now);
            return if band.is_some() {
                CropWait::Waiting
            } else {
                CropWait::Shown
            };
        }
        let Some(since) = self.waiting_since else {
            return CropWait::Shown;
        };
        if placements_shown {
            self.waiting_since = None;
            CropWait::Shown
        } else if now.saturating_duration_since(since) >= PAGE_CROP_WAIT {
            self.waiting_since = None;
            CropWait::GaveUp
        } else {
            CropWait::Waiting
        }
    }
}

#[derive(Default)]
struct PageBands {
    bands: HashMap<gpui::WindowId, PageBand>,
    _closing: Option<gpui::Subscription>,
}

impl gpui::Global for PageBands {}

pub(crate) fn keep_pages_inside(window: &Window, cx: &mut App, band: Option<PageBand>) {
    let window_id = window.window_handle().window_id();
    match band {
        Some(band) => {
            if !cx.has_global::<PageBands>() {
                let closing = cx.on_window_closed(|cx, closed| {
                    if cx.has_global::<PageBands>() {
                        cx.global_mut::<PageBands>().bands.remove(&closed);
                    }
                });
                cx.set_global(PageBands {
                    bands: HashMap::new(),
                    _closing: Some(closing),
                });
            }
            cx.global_mut::<PageBands>().bands.insert(window_id, band);
        }
        None => {
            if cx.has_global::<PageBands>() {
                cx.global_mut::<PageBands>().bands.remove(&window_id);
            }
        }
    }
}

fn laid_out(length: Pixels, scale: f32) -> f32 {
    let device = f32::from(length) * scale;
    (device.abs() - 0.5).ceil().copysign(device) / scale
}

fn uncovered_band(window: &Window, cx: &App) -> Option<gpui::ContentMask<Pixels>> {
    let window_id = window.window_handle().window_id();
    let band = *cx.try_global::<PageBands>()?.bands.get(&window_id)?;
    let viewport = window.viewport_size();
    let scale = usable_scale(window.scale_factor());
    let beyond = |extent: Pixels| f32::from(extent) + 1.0;
    let (left, right) = match band {
        PageBand::RightOf { left, width } => (
            first_whole_point_from(laid_out(left, scale) + laid_out(width, scale), scale),
            beyond(viewport.width),
        ),
        PageBand::LeftOf { left } => (-1.0, last_whole_point_before(laid_out(left, scale), scale)),
    };
    let bounds = Bounds::from_corners(
        gpui::point(gpui::px(left), gpui::px(-1.0)),
        gpui::point(gpui::px(right.max(left)), gpui::px(beyond(viewport.height))),
    );
    Some(window.local_content_mask_from_window_bounds(bounds))
}

const SAME_POINT: f32 = 1e-3;

fn usable_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

fn first_whole_point_from(edge: f32, scale: f32) -> f32 {
    let scale = usable_scale(scale);
    let point = (edge - SAME_POINT).ceil();
    let at_point = (point * scale).ceil();
    let device = if (at_point / scale).round() > point {
        ((point - 0.5) * scale).ceil()
    } else {
        at_point
    };
    (device + 0.25) / scale
}

fn last_whole_point_before(edge: f32, scale: f32) -> f32 {
    let scale = usable_scale(scale);
    let point = (edge + SAME_POINT).floor();
    let at_point = (point * scale).floor();
    let device = if (at_point / scale).round() < point {
        ((point + 0.5) * scale).ceil() - 1.0
    } else {
        at_point
    };
    (device - 0.25) / scale
}

pub(crate) struct InsideUncoveredBand(AnyElement);

pub(crate) fn inside_uncovered_band(view: impl IntoElement) -> InsideUncoveredBand {
    InsideUncoveredBand(view.into_any_element())
}

impl gpui::Element for InsideUncoveredBand {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Self::RequestLayoutState) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let band = uncovered_band(window, cx);
        window.with_content_mask(band, |window| self.0.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let band = uncovered_band(window, cx);
        window.with_content_mask(band, |window| self.0.paint(window, cx));
    }
}

fn holes_by_tab(frames: &[(TabId, Rect)], holes: &[(usize, PageHole)]) -> Vec<(TabId, PageHole)> {
    holes
        .iter()
        .flat_map(|(below, hole)| {
            frames
                .iter()
                .take(*below)
                .map(move |(tab, _)| (tab.clone(), *hole))
        })
        .collect()
}

pub fn page_cover() -> impl IntoElement {
    page_hole(0.0)
}

fn push_hole(measured: &Shared, below: Option<usize>, hole: PageHole) {
    let mut measured = measured.borrow_mut();
    let below = below.unwrap_or(measured.frames.len());
    measured.holes.push((below, hole));
}

fn record_hole(
    window_id: gpui::WindowId,
    measured: &Shared,
    below: Option<usize>,
    hole: PageHole,
    pane: Option<gpui::EntityId>,
    parts: &[gpui::EntityId],
) {
    push_hole(measured, below, hole);
    crate::window::panes::note_hole_in(pane);
    crate::window::parts::note_hole_in(parts);
    crate::window::parts::on_reuse(|| {
        Rc::new(move |_: &mut gpui::Window, _: &mut gpui::App| {
            if let Some(measured) = OPEN_SLOTS.with_borrow(|open| open.get(&window_id).cloned()) {
                push_hole(&measured, None, hole);
            }
        })
    });
}

pub fn page_hole(radius: f32) -> impl IntoElement {
    let pane = crate::window::panes::drawing_pane();
    let parts = crate::window::parts::enclosing_parts();
    canvas(
        move |bounds, window, _| {
            let window_id = window.window_handle().window_id();
            let Some(measured) = OPEN_SLOTS.with_borrow(|open| open.get(&window_id).cloned())
            else {
                return;
            };
            if !has_area(bounds) {
                return;
            }
            let drawn = window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal);
            let bounds = drawn.bounds.intersect(&drawn.content_mask.bounds);
            let scale = window.scale_factor();
            if let Some(frame) = covering_frame(bounds, scale) {
                let hole = PageHole::new(
                    frame,
                    hole_radius(radius, crate::scale::current(), window.paint_scale(), scale),
                );
                record_hole(window_id, &measured, None, hole, pane, &parts);
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

pub fn page_hole_cover(child: AnyElement) -> AnyElement {
    PageHoleCover {
        child,
        pane: crate::window::panes::drawing_pane(),
        parts: crate::window::parts::enclosing_parts(),
        below: None,
    }
    .into_any_element()
}

const MAX_SURFACE_HOLES: usize = 32;
const MAX_MERGE_CANDIDATES: usize = 128;
const MAX_EXACT_COVER_PIECES: usize = 24;

type Surface = (Bounds<Pixels>, Pixels);

fn merged_surfaces(surfaces: Vec<Surface>) -> Vec<Surface> {
    let candidates = bounded_candidates(surfaces);
    let mut kept = without_contained(candidates);
    if kept.len() <= MAX_MERGE_CANDIDATES {
        while let Some(fewer) = join_gapless(&kept) {
            kept = without_contained(fewer);
        }
    }
    within_budget(kept)
}

fn bounded_candidates(surfaces: Vec<Surface>) -> Vec<Surface> {
    let mut unique: std::collections::HashMap<(u32, u32, u32, u32), Surface> =
        std::collections::HashMap::with_capacity(surfaces.len().min(MAX_MERGE_CANDIDATES * 4));
    let mut order: Vec<(u32, u32, u32, u32)> = Vec::new();
    for (bounds, radius) in surfaces {
        if !has_area(bounds) {
            continue;
        }
        let key = (
            f32::from(bounds.origin.x).to_bits(),
            f32::from(bounds.origin.y).to_bits(),
            f32::from(bounds.size.width).to_bits(),
            f32::from(bounds.size.height).to_bits(),
        );
        match unique.entry(key) {
            std::collections::hash_map::Entry::Occupied(mut slot) => {
                if radius > slot.get().1 {
                    slot.get_mut().1 = radius;
                }
            }
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert((bounds, radius));
                order.push(key);
            }
        }
    }
    let mut out: Vec<Surface> = order
        .into_iter()
        .filter_map(|key| unique.remove(&key))
        .collect();
    if out.len() > MAX_MERGE_CANDIDATES {
        let mut indices: Vec<usize> = (0..out.len()).collect();
        let cmp =
            |a: &usize, b: &usize| surface_area(&out[*b].0).total_cmp(&surface_area(&out[*a].0));
        indices.select_nth_unstable_by(MAX_MERGE_CANDIDATES - 1, cmp);
        indices.truncate(MAX_MERGE_CANDIDATES);
        indices.sort_unstable();
        out = indices.into_iter().map(|at| out[at]).collect();
    }
    out
}

fn without_contained(surfaces: Vec<Surface>) -> Vec<Surface> {
    let mut kept: Vec<Surface> = Vec::with_capacity(surfaces.len());
    for (bounds, radius) in surfaces {
        if !has_area(bounds) {
            continue;
        }
        if kept
            .iter()
            .any(|(known, _)| bounds.is_contained_within(known))
        {
            continue;
        }
        kept.retain(|(known, _)| !known.is_contained_within(&bounds));
        kept.push((bounds, radius));
    }
    kept
}

fn touching(a: &Bounds<Pixels>, b: &Bounds<Pixels>) -> bool {
    a.dilate(px(0.5)).intersects(b)
}

fn touching_groups(surfaces: &[Surface]) -> Vec<Vec<usize>> {
    fn root(parent: &mut [usize], mut at: usize) -> usize {
        while parent[at] != at {
            parent[at] = parent[parent[at]];
            at = parent[at];
        }
        at
    }
    let mut parent: Vec<usize> = (0..surfaces.len()).collect();
    for (i, (near, _)) in surfaces.iter().enumerate() {
        for (j, (far, _)) in surfaces.iter().enumerate().skip(i + 1) {
            if touching(near, far) {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                if a != b {
                    parent[b.max(a)] = a.min(b);
                }
            }
        }
    }
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    for at in 0..surfaces.len() {
        let top = root(&mut parent, at);
        match groups.iter_mut().find(|(known, _)| *known == top) {
            Some((_, members)) => members.push(at),
            None => groups.push((top, vec![at])),
        }
    }
    groups.into_iter().map(|(_, members)| members).collect()
}

fn join_gapless(surfaces: &[Surface]) -> Option<Vec<Surface>> {
    let groups = touching_groups(surfaces);
    for members in groups.iter().filter(|members| members.len() > 1) {
        let pieces: Vec<Bounds<Pixels>> = members.iter().map(|&at| surfaces[at].0).collect();
        if covers_without_gaps(&pieces) {
            return Some(joined(surfaces, members));
        }
    }
    for members in groups.iter().filter(|members| members.len() > 2) {
        for (index, &i) in members.iter().enumerate() {
            for &j in &members[index + 1..] {
                let (a, b) = (surfaces[i].0, surfaces[j].0);
                if touching(&a, &b) && covers_without_gaps(&[a, b]) {
                    return Some(joined(surfaces, &[i, j]));
                }
            }
        }
    }
    None
}

fn joined(surfaces: &[Surface], members: &[usize]) -> Vec<Surface> {
    let first = members.iter().copied().min().unwrap_or(0);
    let (bounds, radius) = members
        .iter()
        .fold(surfaces[first], |(bounds, radius), &at| {
            let (next, next_radius) = surfaces[at];
            (bounds.union(&next), radius.max(next_radius))
        });
    surfaces
        .iter()
        .enumerate()
        .filter_map(|(at, surface)| {
            if at == first {
                Some((bounds, radius))
            } else if members.contains(&at) {
                None
            } else {
                Some(*surface)
            }
        })
        .collect()
}

fn surface_area(bounds: &Bounds<Pixels>) -> f32 {
    f32::from(bounds.size.width).max(0.0) * f32::from(bounds.size.height).max(0.0)
}

fn covers_without_gaps(pieces: &[Bounds<Pixels>]) -> bool {
    if pieces.is_empty() || pieces.len() > MAX_EXACT_COVER_PIECES {
        return false;
    }
    let mut xs: Vec<f32> = pieces
        .iter()
        .flat_map(|piece| [f32::from(piece.left()), f32::from(piece.right())])
        .collect();
    let mut ys: Vec<f32> = pieces
        .iter()
        .flat_map(|piece| [f32::from(piece.top()), f32::from(piece.bottom())])
        .collect();
    xs.sort_by(f32::total_cmp);
    xs.dedup();
    ys.sort_by(f32::total_cmp);
    ys.dedup();
    for column in xs.windows(2) {
        if column[1] - column[0] <= 0.0 {
            continue;
        }
        for row in ys.windows(2) {
            if row[1] - row[0] <= 0.0 {
                continue;
            }
            let inside = pieces.iter().any(|piece| {
                f32::from(piece.left()) <= column[0]
                    && column[1] <= f32::from(piece.right())
                    && f32::from(piece.top()) <= row[0]
                    && row[1] <= f32::from(piece.bottom())
            });
            if !inside {
                return false;
            }
        }
    }
    true
}

fn within_budget(surfaces: Vec<Surface>) -> Vec<Surface> {
    if surfaces.len() <= MAX_SURFACE_HOLES {
        return surfaces;
    }
    let mut order: Vec<usize> = (0..surfaces.len()).collect();
    order.sort_by(|a, b| surface_area(&surfaces[*b].0).total_cmp(&surface_area(&surfaces[*a].0)));
    order.truncate(MAX_SURFACE_HOLES);
    order.sort_unstable();
    order.into_iter().map(|at| surfaces[at]).collect()
}

fn record_covered_surfaces(
    window: &Window,
    window_id: gpui::WindowId,
    start: usize,
    below: Option<usize>,
    pane: Option<gpui::EntityId>,
    parts: &[gpui::EntityId],
) {
    let Some(measured) = OPEN_SLOTS.with_borrow(|open| open.get(&window_id).cloned()) else {
        return;
    };
    let scale = window.scale_factor();
    for (bounds, radius) in merged_surfaces(window.painted_surfaces_since(start)) {
        if let Some(frame) = covering_frame(bounds, scale) {
            let hole = PageHole::new(frame, hole_radius(f32::from(radius), 1.0, 1.0, scale));
            record_hole(window_id, &measured, below, hole, pane, parts);
        }
    }
}

struct PageHoleCover {
    child: AnyElement,
    pane: Option<gpui::EntityId>,
    parts: Vec<gpui::EntityId>,
    below: Option<usize>,
}

impl gpui::Element for PageHoleCover {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Self::RequestLayoutState) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let window_id = window.window_handle().window_id();
        self.below = OPEN_SLOTS.with_borrow(|open| {
            open.get(&window_id)
                .map(|measured| measured.borrow().frames.len())
        });
        if self.below.is_some() {
            let pane = self.pane;
            let parts = self.parts.clone();
            window.with_deferred_paint_hook(
                Rc::new(move |window, start| {
                    record_covered_surfaces(window, window_id, start, None, pane, &parts);
                }),
                |window| {
                    self.child.prepaint(window, cx);
                },
            );
        } else {
            self.child.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let start = window.painted_count();
        self.child.paint(window, cx);
        let Some(below) = self.below else {
            return;
        };
        record_covered_surfaces(
            window,
            window.window_handle().window_id(),
            start,
            Some(below),
            self.pane,
            &self.parts,
        );
    }
}

fn has_area(bounds: Bounds<Pixels>) -> bool {
    f32::from(bounds.size.width) > 0.0 && f32::from(bounds.size.height) > 0.0
}

fn hole_radius(points: f32, ui_scale: f32, paint_scale: f32, device_scale: f32) -> f64 {
    let radius = points * ui_scale * paint_scale * device_scale;
    if radius.is_finite() {
        f64::from(radius.max(0.0))
    } else {
        0.0
    }
}

fn covering_frame(bounds: Bounds<Pixels>, scale: f32) -> Option<Rect> {
    let edges = [
        f32::from(bounds.left()) * scale,
        f32::from(bounds.top()) * scale,
        f32::from(bounds.right()) * scale,
        f32::from(bounds.bottom()) * scale,
    ];
    if !edges.iter().all(|edge| edge.is_finite()) || edges[2] <= edges[0] || edges[3] <= edges[1] {
        return None;
    }
    let left = f64::from(edges[0].floor());
    let top = f64::from(edges[1].floor());
    let frame = Rect::new(
        left,
        top,
        f64::from(edges[2].ceil()) - left,
        f64::from(edges[3].ceil()) - top,
    );
    (frame.is_valid() && frame.width > 0.0 && frame.height > 0.0).then_some(frame)
}

fn device_frame(bounds: Bounds<Pixels>, scale: f32) -> Option<Rect> {
    let snap = |edge: Pixels| {
        let scaled = f32::from(edge) * scale;
        f64::from((scaled.abs() - 0.5).ceil().copysign(scaled))
    };
    let left = snap(bounds.left());
    let top = snap(bounds.top());
    let frame = Rect::new(
        left,
        top,
        snap(bounds.right()) - left,
        snap(bounds.bottom()) - top,
    );
    (frame.is_valid() && frame.width > 0.0 && frame.height > 0.0).then_some(frame)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotCorners {
    pub top: f32,
    pub bottom: f32,
}

impl SlotCorners {
    pub fn native(&self) -> gpui::Corners<gpui::Pixels> {
        gpui::Corners {
            top_left: px(self.top),
            top_right: px(self.top),
            bottom_right: px(self.bottom),
            bottom_left: px(self.bottom),
        }
    }
}

pub fn placeholder(c: &Chrome, tab: &Tab, corners: SlotCorners) -> AnyElement {
    let p: &Palette = c.p;
    let url = SharedString::from(display_url(&tab.url));
    let loading = tab.live.loading;
    div()
        .id(SharedString::from(format!("web-placeholder:{}", tab.id)))
        .debug_selector(|| "web-placeholder".into())
        .size_full()
        .relative()
        .rounded_t(px(corners.top))
        .rounded_b(px(corners.bottom))
        .bg(p.card)
        .overflow_hidden()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .when(loading, |this| {
            this.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .h(px(2.))
                    .w(relative(tab.live.progress.clamp(0.05, 1.0)))
                    .bg(p.accent),
            )
        })
        .child(render_favicon(&c.favicon(tab), 32., p))
        .child(
            div()
                .max_w(px(520.))
                .px(px(24.))
                .text_size(px(crate::primitives::tokens::type_size::title()))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .truncate()
                .child(tab_title(tab)),
        )
        .child(
            div()
                .max_w(px(520.))
                .px(px(24.))
                .text_size(px(crate::primitives::tokens::type_size::small()))
                .text_color(p.text_tertiary)
                .truncate()
                .child(url),
        )
        .when(loading, |this| this.child(spinner(14., p.text_secondary)))
        .into_any_element()
}

pub fn docked_corners(
    shape: gpui::Corners<gpui::Pixels>,
    rect: ardia_engine::Rect,
    container: [f32; 2],
) -> gpui::Corners<gpui::Pixels> {
    let zero = gpui::px(0.0);
    let width = f64::from(container[0].max(0.0).trunc());
    let height = f64::from(container[1].max(0.0).trunc());
    let left = rect.x <= 0.5;
    let top = rect.y <= 0.5;
    let right = rect.x + rect.width >= width - 0.5;
    let bottom = rect.y + rect.height >= height - 0.5;
    gpui::Corners {
        top_left: if left && top { shape.top_left } else { zero },
        top_right: if right && top { shape.top_right } else { zero },
        bottom_right: if right && bottom {
            shape.bottom_right
        } else {
            zero
        },
        bottom_left: if left && bottom {
            shape.bottom_left
        } else {
            zero
        },
    }
}

pub const DOCKED_DEVTOOLS_SHARE: f32 = 0.38;

pub fn page_area(
    size: (f32, f32),
    layout: Option<ardia_engine::DevToolsLayout>,
) -> (f32, f32, f32, f32) {
    match layout.filter(|layout| layout.devtools.width > 0.0 && layout.devtools.height > 0.0) {
        Some(layout) => (
            layout.page.x as f32,
            layout.page.y as f32,
            layout.page.width as f32,
            layout.page.height as f32,
        ),
        None => (0.0, 0.0, size.0 * (1.0 - DOCKED_DEVTOOLS_SHARE), size.1),
    }
}

pub(crate) fn web_slot(
    c: &Chrome,
    tab: &Tab,
    page: Option<NativeView>,
    devtools: Option<NativeView>,
    devtools_layout: Option<ardia_engine::DevToolsLayout>,
    corners: SlotCorners,
    slots: Option<&PageSlots>,
) -> AnyElement {
    if let Some(internal) = crate::pages::InternalPage::of(&tab.url)
        .and_then(|internal| crate::pages::internal_page(c, tab, &internal))
    {
        return div()
            .size_full()
            .rounded_t(px(corners.top))
            .rounded_b(px(corners.bottom))
            .overflow_hidden()
            .child(internal)
            .into_any_element();
    }
    let Some(page) = page else {
        let page = placeholder(c, tab, corners);
        return if let Some(slots) = slots {
            div()
                .size_full()
                .relative()
                .child(page)
                .child(slots.measure(&tab.id))
                .into_any_element()
        } else {
            page
        };
    };
    if let (Some(devtools), Some(layout)) = (&devtools, devtools_layout)
        && layout.devtools.width > 0.0
        && layout.devtools.height > 0.0
    {
        let dt = layout.devtools;
        let pg = layout.page;
        return div()
            .size_full()
            .relative()
            .rounded_t(px(corners.top))
            .rounded_b(px(corners.bottom))
            .overflow_hidden()
            .child(
                div()
                    .id(SharedString::from(format!("devtools-pane:{}", tab.id)))
                    .debug_selector(|| "devtools-pane".into())
                    .absolute()
                    .left(gpui::px(dt.x as f32))
                    .top(gpui::px(dt.y as f32))
                    .w(gpui::px(dt.width as f32))
                    .h(gpui::px(dt.height as f32))
                    .child(inside_uncovered_band(devtools.clone())),
            )
            .child(
                div()
                    .id(SharedString::from(format!("page-pane:{}", tab.id)))
                    .debug_selector(|| "page-pane".into())
                    .absolute()
                    .left(gpui::px(pg.x as f32))
                    .top(gpui::px(pg.y as f32))
                    .w(gpui::px(pg.width as f32))
                    .h(gpui::px(pg.height as f32))
                    .when_some(slots, |pane, slots| pane.child(slots.measure(&tab.id)))
                    .child(inside_uncovered_band(page)),
            )
            .into_any_element();
    }
    div()
        .size_full()
        .flex()
        .rounded_t(px(corners.top))
        .rounded_b(px(corners.bottom))
        .overflow_hidden()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .relative()
                .when_some(slots, |pane, slots| pane.child(slots.measure(&tab.id)))
                .child(inside_uncovered_band(page)),
        )
        .when_some(devtools, |this, devtools| {
            this.child(
                div()
                    .flex_none()
                    .w(relative(DOCKED_DEVTOOLS_SHARE))
                    .h_full()
                    .border_l(px(1.))
                    .border_color(c.p.divider)
                    .child(inside_uncovered_band(devtools)),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_slots_snap_both_edges_at_fractional_dpi() {
        let bounds = Bounds::from_corners(
            gpui::point(gpui::px(1.0), gpui::px(17.0)),
            gpui::point(gpui::px(101.5), gpui::px(250.0)),
        );
        assert_eq!(
            device_frame(bounds, 1.0),
            Some(Rect::new(1.0, 17.0, 100.0, 233.0))
        );
        assert_eq!(
            device_frame(bounds, 1.5),
            Some(Rect::new(1.0, 25.0, 151.0, 350.0))
        );
        assert_eq!(device_frame(bounds, f32::NAN), None);
    }

    #[gpui::test]
    fn desktop_page_slots_follow_sidebar_resize_split_and_visibility(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::tests::support::Browser;
        use ardia_state::Action;
        use ardia_state::model::{Orientation, TabLayout};
        let browser = Browser::open_with(cx, |host| host.enable_page_slots());
        let size = |cx: &gpui::TestAppContext, width, height| {
            gpui::VisualTestContext::from_window(browser.handle.into(), cx)
                .simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
        };
        let frames = |cx: &mut gpui::TestAppContext| {
            browser.redraw(cx);
            browser.host.measured_page_slots()
        };
        size(cx, 1150.0, 820.0);
        let visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_scale_factor_change(1.0);
        let first = browser.active();
        let open = frames(cx);
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].0, first);
        visual.simulate_scale_factor_change(2.0);
        let scaled = frames(cx);
        assert_eq!(scaled.len(), 1);
        assert_eq!(scaled[0].0, first);
        assert!((scaled[0].1.width - 2.0 * open[0].1.width).abs() <= 2.0);
        assert!((scaled[0].1.height - 2.0 * open[0].1.height).abs() <= 2.0);
        visual.simulate_scale_factor_change(1.0);
        browser.act(
            cx,
            Action::ToggleSidebar {
                window: browser.window.clone(),
            },
        );
        browser
            .handle
            .update(cx, |view, _, _| view.dock.snap(0.0))
            .unwrap();
        let closed = frames(cx);
        assert!(closed[0].1.width > open[0].1.width);
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: ardia_state::settings::SettingsPatch::new().set("autoHideTabs", true),
                from_sync: false,
            },
        );
        let auto_hidden = frames(cx);
        browser.act(
            cx,
            Action::SetSidebarPeeking {
                window: browser.window.clone(),
                peeking: true,
            },
        );
        assert_eq!(frames(cx), auto_hidden);
        size(cx, 980.0, 730.0);
        let resized = frames(cx);
        assert!(resized[0].1.width < auto_hidden[0].1.width);
        assert!(resized[0].1.height < auto_hidden[0].1.height);
        browser.act(
            cx,
            Action::ToggleSidebar {
                window: browser.window.clone(),
            },
        );
        browser.act(
            cx,
            Action::SetTabLayout {
                window: Some(browser.window.clone()),
                layout: TabLayout::Top,
            },
        );
        let top = frames(cx);
        assert_ne!(top, resized);
        let second = browser.new_tab(cx, "https://second.example/");
        assert_eq!(
            frames(cx)
                .iter()
                .map(|(id, _)| id.clone())
                .collect::<Vec<_>>(),
            vec![second.clone()]
        );
        browser.act(
            cx,
            Action::SplitTabs {
                tabs: vec![first.clone(), second.clone()],
                orientation: Orientation::Horizontal,
            },
        );
        let horizontal = frames(cx);
        assert_eq!(horizontal.len(), 2);
        assert_ne!(horizontal[0].1.x, horizontal[1].1.x);
        browser.act(
            cx,
            Action::RemoveFromSplit {
                tab: second.clone(),
            },
        );
        browser.act(
            cx,
            Action::SplitTabs {
                tabs: vec![first, second],
                orientation: Orientation::Vertical,
            },
        );
        let vertical = frames(cx);
        assert_eq!(vertical.len(), 2);
        assert_ne!(vertical[0].1.y, vertical[1].1.y);
    }

    #[test]
    fn docked_corners_round_only_outer_edges() {
        let shape = gpui::Corners {
            top_left: gpui::px(10.0),
            top_right: gpui::px(10.0),
            bottom_right: gpui::px(12.0),
            bottom_left: gpui::px(12.0),
        };
        let z = gpui::px(0.0);
        let bottom_page = docked_corners(
            shape,
            ardia_engine::Rect {
                x: 0.0,
                y: 0.0,
                width: 1000.0,
                height: 400.0,
            },
            [1000.0, 700.0],
        );
        assert_eq!(bottom_page.top_left, gpui::px(10.0));
        assert_eq!(bottom_page.top_right, gpui::px(10.0));
        assert_eq!(bottom_page.bottom_left, z);
        assert_eq!(bottom_page.bottom_right, z);

        let left_page = docked_corners(
            shape,
            ardia_engine::Rect {
                x: 320.0,
                y: 0.0,
                width: 680.0,
                height: 700.0,
            },
            [1000.0, 700.0],
        );
        assert_eq!(left_page.top_left, z);
        assert_eq!(left_page.bottom_left, z);
        assert_eq!(left_page.top_right, gpui::px(10.0));
        assert_eq!(left_page.bottom_right, gpui::px(12.0));

        let right_page = docked_corners(
            shape,
            ardia_engine::Rect {
                x: 0.0,
                y: 0.0,
                width: 680.0,
                height: 700.0,
            },
            [1000.0, 700.0],
        );
        assert_eq!(right_page.top_left, gpui::px(10.0));
        assert_eq!(right_page.bottom_left, gpui::px(12.0));
        assert_eq!(right_page.top_right, z);
        assert_eq!(right_page.bottom_right, z);

        let scaled_bottom_devtools = docked_corners(
            shape,
            ardia_engine::Rect {
                x: 0.0,
                y: 400.0,
                width: 1000.0,
                height: 300.0,
            },
            [1000.9, 700.9],
        );
        assert_eq!(scaled_bottom_devtools.top_left, z);
        assert_eq!(scaled_bottom_devtools.top_right, z);
        assert_eq!(scaled_bottom_devtools.bottom_left, gpui::px(12.0));
        assert_eq!(scaled_bottom_devtools.bottom_right, gpui::px(12.0));
    }

    #[test]
    fn page_holes_cover_every_device_pixel_an_overlay_touches() {
        let bounds = Bounds::from_corners(
            gpui::point(gpui::px(10.4), gpui::px(20.6)),
            gpui::point(gpui::px(110.2), gpui::px(80.1)),
        );
        assert_eq!(
            covering_frame(bounds, 1.0),
            Some(Rect::new(10.0, 20.0, 101.0, 61.0))
        );
        assert_eq!(
            covering_frame(bounds, 1.5),
            Some(Rect::new(15.0, 30.0, 151.0, 91.0))
        );
        let empty = Bounds::from_corners(
            gpui::point(gpui::px(10.0), gpui::px(20.0)),
            gpui::point(gpui::px(10.0), gpui::px(80.0)),
        );
        assert_eq!(covering_frame(empty, 1.0), None);
        let fractional_width = Bounds::from_corners(
            gpui::point(gpui::px(10.4), gpui::px(20.0)),
            gpui::point(gpui::px(10.4), gpui::px(80.0)),
        );
        assert_eq!(covering_frame(fractional_width, 1.0), None);
        let fractional_height = Bounds::from_corners(
            gpui::point(gpui::px(10.0), gpui::px(20.6)),
            gpui::point(gpui::px(90.0), gpui::px(20.6)),
        );
        assert_eq!(covering_frame(fractional_height, 1.5), None);
        assert!(!has_area(fractional_width));
        assert_eq!(covering_frame(bounds, f32::NAN), None);
    }

    #[test]
    fn a_hole_cuts_only_the_pages_drawn_beneath_it() {
        let main = TabId::new("main");
        let peek = TabId::new("peek");
        let frames = [
            (main.clone(), Rect::new(0.0, 0.0, 800.0, 600.0)),
            (peek.clone(), Rect::new(100.0, 80.0, 600.0, 440.0)),
        ];
        let scrim = PageHole::new(Rect::new(0.0, 0.0, 800.0, 600.0), 12.0);
        let menu = PageHole::new(Rect::new(300.0, 200.0, 200.0, 300.0), 10.0);
        assert_eq!(
            holes_by_tab(&frames, &[(1, scrim), (2, menu)]),
            vec![(main.clone(), scrim), (main, menu), (peek, menu)]
        );
        assert!(holes_by_tab(&frames, &[(0, menu)]).is_empty());
    }

    struct ScaledHoleProbe {
        host: Arc<dyn crate::UiHost>,
    }

    impl gpui::Render for ScaledHoleProbe {
        fn render(
            &mut self,
            window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let slots = PageSlots::collect(&self.host, &WindowId::new("probe"), window, cx)
                .expect("the mock host tracks page slots");
            div()
                .size_full()
                .relative()
                .child(slots.measure(&TabId::new("page")))
                .child(
                    div()
                        .id("scaled-ancestor")
                        .absolute()
                        .left_0()
                        .top_0()
                        .w(gpui::px(800.0))
                        .h(gpui::px(600.0))
                        .scale(0.5)
                        .child(
                            div()
                                .absolute()
                                .left(gpui::px(100.0))
                                .top(gpui::px(100.0))
                                .w(gpui::px(200.0))
                                .h(gpui::px(100.0))
                                .child(page_hole(0.0)),
                        ),
                )
        }
    }

    #[gpui::test]
    fn a_hole_follows_a_scaled_ancestor_to_where_its_surface_is_drawn(
        cx: &mut gpui::TestAppContext,
    ) {
        let mock = crate::mock::MockUiHost::new(Arc::new(ardia_state::BrowserStore::in_memory(
            ardia_state::BrowserState::default(),
            ardia_state::IdGen::with_launch("hole-probe"),
        )));
        mock.enable_page_slots();
        let host: Arc<dyn crate::UiHost> = mock.clone();
        let window = cx.add_window(|_, _| ScaledHoleProbe { host });
        let visual = gpui::VisualTestContext::from_window(window.into(), cx);
        visual.simulate_resize(gpui::size(gpui::px(800.0), gpui::px(600.0)));
        visual.simulate_scale_factor_change(1.0);
        window
            .update(cx, |_, window, cx| {
                window.refresh();
                cx.notify();
            })
            .expect("the probe is open");
        cx.run_until_parked();
        let holes = mock.measured_page_holes();
        assert_eq!(
            holes.iter().map(|hole| hole.frame).collect::<Vec<_>>(),
            vec![Rect::new(250.0, 200.0, 100.0, 50.0)],
            "a panel at (100, 100, 200 × 100) under a half-scale ancestor about (400, 300) draws at (250, 200, 100 × 50)"
        );
    }

    struct DeferredCoverProbe {
        host: Arc<dyn crate::UiHost>,
    }

    impl gpui::Render for DeferredCoverProbe {
        fn render(
            &mut self,
            window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let slots = PageSlots::collect(&self.host, &WindowId::new("win"), window, cx)
                .expect("the probe tracks page slots");
            let overlay = div()
                .size_full()
                .child(gpui::deferred(
                    div()
                        .absolute()
                        .left(gpui::px(40.0))
                        .top(gpui::px(50.0))
                        .w(gpui::px(120.0))
                        .h(gpui::px(40.0))
                        .bg(gpui::rgb(0x112233))
                        .child(gpui::deferred(
                            div()
                                .absolute()
                                .left(gpui::px(220.0))
                                .top(gpui::px(100.0))
                                .w(gpui::px(80.0))
                                .h(gpui::px(60.0))
                                .bg(gpui::rgb(0x445566)),
                        )),
                ))
                .into_any_element();
            div()
                .size_full()
                .relative()
                .child(slots.measure(&TabId::new("page")))
                .child(page_hole_cover(overlay))
        }
    }

    #[gpui::test]
    fn deferred_and_nested_deferred_overlays_inside_page_hole_cover_record_holes(
        cx: &mut gpui::TestAppContext,
    ) {
        let mock = crate::mock::MockUiHost::new(Arc::new(ardia_state::BrowserStore::in_memory(
            ardia_state::BrowserState::default(),
            ardia_state::IdGen::with_launch("deferred-cover"),
        )));
        mock.enable_page_slots();
        let host: Arc<dyn crate::UiHost> = mock.clone();
        let window = cx.add_window(|_, _| DeferredCoverProbe { host });
        let visual = gpui::VisualTestContext::from_window(window.into(), cx);
        visual.simulate_resize(gpui::size(gpui::px(800.0), gpui::px(600.0)));
        visual.simulate_scale_factor_change(1.0);
        window
            .update(cx, |_, window, cx| {
                window.refresh();
                cx.notify();
            })
            .expect("the probe is open");
        cx.run_until_parked();
        let frames: Vec<Rect> = mock
            .measured_page_holes()
            .into_iter()
            .map(|hole| hole.frame)
            .collect();
        assert!(
            frames.contains(&Rect::new(40.0, 50.0, 120.0, 40.0)),
            "deferred overlay surface should produce a page hole, got {frames:?}"
        );
        assert!(
            frames.contains(&Rect::new(260.0, 150.0, 80.0, 60.0)),
            "nested deferred overlay surface should also produce a page hole, got {frames:?}"
        );
    }

    fn write_band(window: &Window, cx: &mut App, band: PageBand) {
        keep_pages_inside(window, cx, Some(band));
    }

    fn remembered_bands(cx: &mut gpui::TestAppContext) -> Vec<gpui::WindowId> {
        cx.update(|cx| {
            cx.try_global::<PageBands>()
                .map(|bands| bands.bands.keys().copied().collect())
                .unwrap_or_default()
        })
    }

    fn band_beside_handle(handle: crate::window::layout::Rect, trailing: bool) -> PageBand {
        band_beside(handle, trailing)
    }

    struct BandProbe {
        page: Option<NativeView>,
        page_rect: Bounds<Pixels>,
        scale: f32,
        band: Option<PageBand>,
        handle: Option<(crate::window::layout::Rect, bool)>,
    }

    impl gpui::Render for BandProbe {
        fn render(
            &mut self,
            window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            if let Some(band) = self.band {
                write_band(window, cx, band);
            }
            let emit =
                crate::msg::Emit::new(cx.entity().downgrade(), |_: &mut BandProbe, _, _, _| {});
            div()
                .size_full()
                .relative()
                .when_some(self.page.clone(), |this, page| {
                    this.child(
                        div()
                            .id("scaled-page")
                            .absolute()
                            .left(self.page_rect.left())
                            .top(self.page_rect.top())
                            .w(self.page_rect.size.width)
                            .h(self.page_rect.size.height)
                            .when((self.scale - 1.0).abs() > 1e-4, |this| {
                                this.scale(self.scale)
                            })
                            .child(inside_uncovered_band(page)),
                    )
                })
                .when_some(self.handle, |this, (rect, trailing)| {
                    this.child(crate::sidebar::resize::resize_handle(
                        &emit,
                        crate::sidebar::resize::HandleSpec {
                            window: "band-probe".into(),
                            rect,
                            trailing,
                            sidebar_x: 0.0,
                            sidebar_width: 0.0,
                        },
                    ))
                })
        }
    }

    struct ShownPage {
        bounds: Bounds<gpui::ScaledPixels>,
        shown: Bounds<gpui::ScaledPixels>,
        scale: f32,
        handle: Option<Bounds<Pixels>>,
        window: gpui::AnyWindowHandle,
    }

    struct Probe {
        viewport: gpui::Size<Pixels>,
        display_scale: f32,
        page_scale: f32,
        page_rect: Bounds<Pixels>,
        band: Option<PageBand>,
        handle: Option<(crate::window::layout::Rect, bool)>,
        with_page: bool,
        round_visible_clip: bool,
        first_draw_only: bool,
    }

    impl Probe {
        fn new(band: PageBand) -> Self {
            Probe {
                viewport: gpui::size(gpui::px(800.0), gpui::px(600.0)),
                display_scale: 1.0,
                page_scale: 1.0,
                page_rect: Bounds::new(
                    gpui::point(gpui::px(100.0), gpui::px(50.0)),
                    gpui::size(gpui::px(600.0), gpui::px(500.0)),
                ),
                band: Some(band),
                handle: None,
                with_page: true,
                round_visible_clip: false,
                first_draw_only: false,
            }
        }

        fn shown(self, cx: &mut gpui::TestAppContext) -> ShownPage {
            let (page_rect, scale, band, handle) =
                (self.page_rect, self.page_scale, self.band, self.handle);
            let (round_visible_clip, with_page) = (self.round_visible_clip, self.with_page);
            let window = cx.add_window(move |window, cx| {
                let page = with_page.then(|| {
                    let page = unsafe {
                        NativeView::new(
                            std::ptr::NonNull::new(0x4200_0600 as *mut std::ffi::c_void)
                                .expect("a page handle"),
                            window,
                            cx,
                        )
                    }
                    .expect("the test platform hosts native views");
                    page.set_round_visible_clip(round_visible_clip);
                    page
                });
                BandProbe {
                    page,
                    page_rect,
                    scale,
                    band,
                    handle,
                }
            });
            let mut visual = gpui::VisualTestContext::from_window(window.into(), cx);
            if !self.first_draw_only {
                visual.simulate_resize(self.viewport);
                visual.simulate_scale_factor_change(self.display_scale);
                window
                    .update(&mut visual, |_, window, cx| {
                        window.refresh();
                        cx.notify();
                    })
                    .expect("the probe is open");
                visual.run_until_parked();
            }
            let handle = visual.debug_bounds("sidebar-resize");
            window
                .update(cx, |_, window, _| {
                    let scene = window.rendered_scene().flatten_groups();
                    let (bounds, shown) = scene
                        .attached_native_views()
                        .next()
                        .map(|page| {
                            (
                                page.bounds,
                                page.bounds.intersect(&page.content_mask.bounds),
                            )
                        })
                        .unwrap_or_default();
                    ShownPage {
                        bounds,
                        shown,
                        scale: window.scale_factor(),
                        handle,
                        window: window.window_handle(),
                    }
                })
                .expect("the probe is open")
        }
    }

    fn starts_at(edge: f32) -> PageBand {
        PageBand::RightOf {
            left: gpui::px(edge),
            width: Pixels::ZERO,
        }
    }

    fn ends_at(edge: f32) -> PageBand {
        PageBand::LeftOf {
            left: gpui::px(edge),
        }
    }

    #[gpui::test]
    fn a_scaled_page_is_cropped_where_the_band_is_in_the_window_beside_a_left_sidebar(
        cx: &mut gpui::TestAppContext,
    ) {
        let page = Probe {
            page_scale: 0.8,
            ..Probe::new(starts_at(203.0))
        }
        .shown(cx);
        assert!(
            (page.shown.left().0 - 203.0).abs() <= 1.0,
            "the crop starts at the resize edge's end in the window: {:?}",
            page.shown
        );
        assert_eq!(
            page.shown.right(),
            page.bounds.right(),
            "nothing is cut on the far side"
        );
    }

    #[gpui::test]
    fn a_scaled_page_is_cropped_where_the_band_is_in_the_window_beside_a_right_sidebar(
        cx: &mut gpui::TestAppContext,
    ) {
        let page = Probe {
            page_scale: 0.9,
            ..Probe::new(ends_at(597.0))
        }
        .shown(cx);
        assert!(
            (page.shown.right().0 - 597.0).abs() <= 1.0,
            "the crop ends at the resize edge's start in the window: {:?}",
            page.shown
        );
        assert_eq!(
            page.shown.left(),
            page.bounds.left(),
            "nothing is cut on the far side"
        );
    }

    #[gpui::test]
    fn a_new_window_is_cropped_from_its_first_frame(cx: &mut gpui::TestAppContext) {
        let page = Probe {
            first_draw_only: true,
            ..Probe::new(starts_at(203.0))
        }
        .shown(cx);
        assert_eq!(
            wayland_logical(page.shown.left(), page.scale),
            203.0,
            "the page starts beside the sidebar on the window's first frame: {:?}",
            page.shown
        );
    }

    #[gpui::test]
    fn a_closed_window_leaves_no_band_behind(cx: &mut gpui::TestAppContext) {
        let first = Probe::new(starts_at(203.0)).shown(cx);
        assert!(!first.shown.is_empty());
        let windows = cx.update(|cx| cx.windows());
        let closed = windows[0];
        closed
            .update(cx, |_, window, _| window.remove_window())
            .expect("the first probe is open");
        cx.run_until_parked();
        Probe::new(starts_at(203.0)).shown(cx);
        let remembered = remembered_bands(cx);
        assert!(
            !remembered.contains(&closed.window_id()),
            "the closed window's band is forgotten: {remembered:?}"
        );
    }

    fn page_beside_the_laid_out_handle(
        cx: &mut gpui::TestAppContext,
        display_scale: f32,
        handle: crate::window::layout::Rect,
        trailing: bool,
        round_visible_clip: bool,
    ) -> (f32, f32) {
        let page = Probe {
            display_scale,
            handle: Some((handle, trailing)),
            round_visible_clip,
            ..Probe::new(band_beside_handle(handle, trailing))
        }
        .shown(cx);
        let laid_out = page.handle.expect("the resize handle is laid out");
        if trailing {
            (
                wayland_logical(page.shown.right(), page.scale),
                f32::from(laid_out.left()),
            )
        } else {
            (
                wayland_logical(page.shown.left(), page.scale),
                f32::from(laid_out.right()),
            )
        }
    }

    #[gpui::test]
    fn the_page_starts_at_the_first_point_past_the_laid_out_left_resize_edge(
        cx: &mut gpui::TestAppContext,
    ) {
        for display_scale in [1.25, 1.5, 2.0] {
            for x in [195.0, 197.01, 196.6] {
                for round_visible_clip in [false, true] {
                    let handle = crate::window::layout::Rect::new(x, 60.0, 8.0, 400.0);
                    let (page_left, handle_right) = page_beside_the_laid_out_handle(
                        cx,
                        display_scale,
                        handle,
                        false,
                        round_visible_clip,
                    );
                    assert_eq!(
                        page_left,
                        (handle_right - 1e-3).ceil(),
                        "at {display_scale}x, handle at {x}, round_visible_clip {round_visible_clip}: the page starts at the first whole point at or past the handle's laid-out end {handle_right}"
                    );
                }
            }
        }
    }

    #[gpui::test]
    fn the_page_ends_at_the_last_point_before_the_laid_out_right_resize_edge(
        cx: &mut gpui::TestAppContext,
    ) {
        for display_scale in [1.25, 1.5, 2.0] {
            for x in [595.0, 587.0, 588.4] {
                for round_visible_clip in [false, true] {
                    let handle = crate::window::layout::Rect::new(x, 60.0, 8.0, 400.0);
                    let (page_right, handle_left) = page_beside_the_laid_out_handle(
                        cx,
                        display_scale,
                        handle,
                        true,
                        round_visible_clip,
                    );
                    assert_eq!(
                        page_right,
                        (handle_left + 1e-3).floor(),
                        "at {display_scale}x, handle at {x}, round_visible_clip {round_visible_clip}: the page ends at the last whole point at or before the handle's laid-out start {handle_left}"
                    );
                }
            }
        }
    }

    #[gpui::test]
    fn a_window_that_closes_before_drawing_a_page_leaves_no_band_behind(
        cx: &mut gpui::TestAppContext,
    ) {
        let shown = Probe {
            with_page: false,
            ..Probe::new(starts_at(203.0))
        }
        .shown(cx);
        shown
            .window
            .update(cx, |_, window, _| window.remove_window())
            .expect("the probe is open");
        cx.run_until_parked();
        assert!(
            !remembered_bands(cx).contains(&shown.window.window_id()),
            "the closed window's band is forgotten"
        );
    }

    #[gpui::test]
    fn a_quit_app_leaves_no_band_for_the_next_app_on_the_thread(
        first: &mut gpui::TestAppContext,
        second: &mut gpui::TestAppContext,
    ) {
        let cropped = Probe::new(starts_at(203.0)).shown(first);
        assert!(cropped.shown.left() > cropped.bounds.left());
        first.quit();
        let page = Probe {
            band: None,
            ..Probe::new(starts_at(203.0))
        }
        .shown(second);
        assert_eq!(
            page.shown, page.bounds,
            "a window that sets no band shows its whole page"
        );
    }

    #[gpui::test]
    fn two_apps_on_one_thread_keep_their_own_bands(
        first: &mut gpui::TestAppContext,
        second: &mut gpui::TestAppContext,
    ) {
        let cropped = Probe::new(starts_at(203.0)).shown(first);
        assert!(cropped.shown.left() > cropped.bounds.left());
        let page = Probe {
            band: None,
            ..Probe::new(starts_at(203.0))
        }
        .shown(second);
        assert_eq!(
            page.shown, page.bounds,
            "another app's band never crops this app's page"
        );
    }

    fn wayland_logical(device: gpui::ScaledPixels, scale: f32) -> f32 {
        (device.0 / scale).round()
    }

    #[gpui::test]
    fn a_left_sidebar_never_crops_the_far_edge_of_a_page_that_fills_the_window(
        cx: &mut gpui::TestAppContext,
    ) {
        let page = Probe {
            viewport: gpui::size(gpui::px(928.0), gpui::px(600.0)),
            display_scale: 1.25,
            page_rect: Bounds::new(
                gpui::point(gpui::px(0.0), gpui::px(50.0)),
                gpui::size(gpui::px(928.0), gpui::px(500.0)),
            ),
            ..Probe::new(starts_at(203.0))
        }
        .shown(cx);
        assert_eq!(
            page.shown.right(),
            page.bounds.right(),
            "the page's far edge reaches the window's edge: {:?}",
            page.shown
        );
    }

    #[test]
    fn hole_corners_follow_the_ui_scale_the_paint_scale_and_the_display() {
        assert_eq!(hole_radius(12.0, 1.0, 1.0, 1.0), 12.0);
        assert_eq!(hole_radius(12.0, 1.25, 1.0, 2.0), 30.0);
        assert_eq!(hole_radius(12.0, 0.875, 1.0, 1.0), 10.5);
        assert_eq!(hole_radius(12.0, 1.0, 0.5, 2.0), 12.0);
        assert_eq!(hole_radius(-3.0, 1.0, 1.0, 1.0), 0.0);
        assert_eq!(hole_radius(12.0, f32::NAN, 1.0, 1.0), 0.0);
    }

    #[gpui::test]
    fn desktop_menus_and_the_command_bar_cut_holes_where_they_draw_over_the_page(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::msg::{MenuTarget, Msg};
        use crate::tests::support::Browser;
        let browser = Browser::open_with(cx, |host| host.enable_page_slots());
        let visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_resize(gpui::size(gpui::px(1150.0), gpui::px(820.0)));
        visual.simulate_scale_factor_change(1.0);
        let holes = |cx: &mut gpui::TestAppContext| {
            browser.redraw(cx);
            cx.run_until_parked();
            browser.host.measured_page_holes()
        };
        let send = |cx: &mut gpui::TestAppContext, msg: Msg| {
            browser
                .handle
                .update(cx, |view, window, cx| view.handle(msg, window, cx))
                .expect("the window is open");
        };
        assert!(holes(cx).is_empty(), "nothing is drawn over the page");
        let page = browser.host.measured_page_slots()[0].1;
        let at = gpui::point(
            gpui::px((page.x + 120.0) as f32),
            gpui::px((page.y + 120.0) as f32),
        );
        send(cx, Msg::Menu(Some((MenuTarget::SidebarOverflow, at))));
        let menu = holes(cx);
        let inside = |hole: &PageHole, x: f64, y: f64| {
            hole.frame.x <= x
                && hole.frame.y <= y
                && x < hole.frame.x + hole.frame.width
                && y < hole.frame.y + hole.frame.height
        };
        let probe = (page.x + 130.0, page.y + 130.0);
        assert!(
            menu.iter()
                .any(|hole| inside(hole, probe.0, probe.1) && hole.radius > 0.0),
            "the menu at {at:?} leaves no hole in the page: {menu:?}"
        );
        assert!(
            menu.iter()
                .all(|hole| hole.frame.width < page.width && hole.frame.height < page.height),
            "a menu cuts only itself out of the page: {menu:?}"
        );
        send(cx, Msg::CloseOverlays);
        assert!(holes(cx).is_empty(), "a closed menu gives the page back");
        browser.keys(cx, "cmd-l");
        let bar = holes(cx);
        assert!(
            !bar.is_empty(),
            "the command bar over the page leaves no hole in it"
        );
        assert!(
            bar.iter().any(|hole| hole.frame.width >= 300.0),
            "the command bar's hole is too small: {bar:?}"
        );
    }

    fn slotted_browser(cx: &mut gpui::TestAppContext) -> crate::tests::support::Browser {
        let browser =
            crate::tests::support::Browser::open_with(cx, |host| host.enable_page_slots());
        let visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
        visual.simulate_resize(gpui::size(gpui::px(1150.0), gpui::px(820.0)));
        visual.simulate_scale_factor_change(1.0);
        browser.redraw(cx);
        cx.run_until_parked();
        browser
    }

    #[gpui::test]
    fn a_press_in_the_page_closes_an_open_menu_as_the_click_catcher_would(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::msg::{MenuTarget, Msg};
        let browser = slotted_browser(cx);
        let tab = browser.active();
        browser
            .handle
            .update(cx, |view, window, cx| {
                view.handle(
                    Msg::Menu(Some((
                        MenuTarget::SidebarOverflow,
                        gpui::point(gpui::px(400.0), gpui::px(200.0)),
                    ))),
                    window,
                    cx,
                )
            })
            .expect("the window is open");
        browser.redraw(cx);
        cx.run_until_parked();
        assert!(browser.view(cx, |view| view.ui.menu.is_some()));
        assert!(
            browser.host.page_is_inert(&browser.window),
            "an open menu holds presses away from the page"
        );
        browser.host.press_page(&browser.window);
        cx.run_until_parked();
        assert!(
            browser.view(cx, |view| view.ui.menu.is_none()),
            "a press in the page closes the menu"
        );
        browser.redraw(cx);
        cx.run_until_parked();
        assert!(
            !browser.host.page_is_inert(&browser.window),
            "the page takes presses again once the menu is gone"
        );
        browser.redraw(cx);
        cx.run_until_parked();
        browser.host.press_page(&browser.window);
        cx.run_until_parked();
        assert_eq!(
            browser.active(),
            tab,
            "a press with nothing open changes nothing"
        );
    }

    #[test]
    fn overlay_surfaces_merge_what_overlaps_and_keep_separate_badges_apart() {
        let rect = |x: f32, y: f32, w: f32, h: f32| {
            Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h)))
        };
        let merged = merged_surfaces(vec![
            (rect(10.0, 10.0, 40.0, 20.0), px(6.0)),
            (rect(14.0, 14.0, 8.0, 10.0), px(0.0)),
            (rect(200.0, 300.0, 40.0, 20.0), px(4.0)),
        ]);
        assert_eq!(
            merged,
            vec![
                (rect(10.0, 10.0, 40.0, 20.0), px(6.0)),
                (rect(200.0, 300.0, 40.0, 20.0), px(4.0)),
            ],
            "a label inside its badge adds nothing, and two badges stay two holes"
        );
        let pieces = merged_surfaces(vec![
            (rect(3.0, 1.0, 34.0, 22.0), px(0.0)),
            (rect(0.0, 0.0, 40.0, 1.0), px(6.0)),
            (rect(0.0, 23.0, 40.0, 1.0), px(6.0)),
            (rect(0.0, 1.0, 3.0, 22.0), px(6.0)),
            (rect(37.0, 1.0, 3.0, 22.0), px(6.0)),
        ]);
        assert_eq!(
            pieces,
            vec![(rect(0.0, 0.0, 40.0, 24.0), px(6.0))],
            "a rounded badge painted as touching pieces is one hole"
        );
    }

    #[test]
    fn a_full_size_wrapper_with_only_a_border_cuts_four_strips_and_leaves_the_page_center() {
        let rect = |x: f32, y: f32, w: f32, h: f32| {
            Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h)))
        };
        let strips = vec![
            (rect(0.0, 0.0, 1000.0, 2.0), px(0.0)),
            (rect(0.0, 798.0, 1000.0, 2.0), px(0.0)),
            (rect(0.0, 2.0, 2.0, 796.0), px(0.0)),
            (rect(998.0, 2.0, 2.0, 796.0), px(0.0)),
        ];
        let holes = merged_surfaces(strips.clone());
        assert_eq!(holes, strips, "each border strip stays its own thin hole");
        let center = gpui::point(px(500.0), px(400.0));
        assert!(
            holes.iter().all(|(bounds, _)| !bounds.contains(&center)),
            "the page center stays uncovered"
        );
    }

    #[test]
    fn many_separate_badges_keep_the_largest_and_never_span_the_gaps_between_them() {
        let rect = |x: f32, y: f32, w: f32, h: f32| {
            Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(w), px(h)))
        };
        let badges: Vec<(Bounds<Pixels>, Pixels)> = (0..35)
            .map(|index| {
                let side = if index >= 32 { 20.0 } else { 12.0 };
                (rect(index as f32 * 30.0, 0.0, side, side), px(4.0))
            })
            .collect();
        let holes = merged_surfaces(badges.clone());
        assert_eq!(holes.len(), MAX_SURFACE_HOLES);
        for (bounds, _) in &holes {
            assert!(
                badges.iter().any(|(badge, _)| badge == bounds),
                "{bounds:?} is one badge, not a box across the gaps"
            );
        }
        for (badge, _) in &badges[32..] {
            assert!(
                holes.iter().any(|(bounds, _)| bounds == badge),
                "the larger badges are kept first"
            );
        }
        let gap = gpui::point(px(20.0), px(6.0));
        assert!(holes.iter().all(|(bounds, _)| !bounds.contains(&gap)));
    }

    #[gpui::test]
    fn a_hole_drawn_in_a_cached_part_is_measured_again_when_the_part_is_reused(
        cx: &mut gpui::TestAppContext,
    ) {
        let visual = cx.add_empty_window();
        visual.update(|window, cx| {
            let window_id = window.window_handle().window_id();
            let measured: Shared = Rc::new(RefCell::new(Measured::default()));
            OPEN_SLOTS.with_borrow_mut(|open| open.insert(window_id, Rc::clone(&measured)));
            let hole = PageHole::new(Rect::new(10.0, 20.0, 30.0, 40.0), 4.0);
            let hooks = crate::window::parts::collecting_reuse_hooks(|| {
                record_hole(window_id, &measured, None, hole, None, &[])
            });
            assert_eq!(measured.borrow().holes, vec![(0, hole)]);
            assert_eq!(
                hooks.len(),
                1,
                "the hole leaves a hook for when its part is reused"
            );
            measured.borrow_mut().holes.clear();
            for hook in &hooks {
                hook(window, cx);
            }
            assert_eq!(
                measured.borrow().holes,
                vec![(0, hole)],
                "reusing the cached part measures its hole again"
            );
            OPEN_SLOTS.with_borrow_mut(|open| open.remove(&window_id));
        });
    }

    #[derive(Clone, PartialEq)]
    struct CardSpec;

    struct PanedHoleProbe {
        host: Arc<dyn crate::UiHost>,
        state: Arc<ardia_state::BrowserState>,
        browser: Arc<ardia_state::windows::BrowserWindow>,
        look: crate::look::Look,
        layout: crate::window::layout::ChromeLayout,
        ui: crate::window::chrome::ChromeUi,
        sections: Rc<crate::sidebar::model::Sections>,
        rename: gpui::Entity<crate::primitives::text_input::TextInput>,
        emit: crate::msg::Emit,
        pane: crate::window::panes::PaneSlot<CardSpec>,
    }

    impl PanedHoleProbe {
        fn ignore(&mut self, _: crate::msg::Msg, _: &mut Window, _: &mut gpui::Context<Self>) {}
    }

    fn card_in_a_part(
        c: &crate::window::chrome::Chrome,
        _: &CardSpec,
        _: &mut Window,
        _: &mut gpui::App,
    ) -> gpui::AnyElement {
        crate::window::parts::sidebar_part(c, "probe-card", 0, false, |_| {
            gpui::deferred(
                div()
                    .absolute()
                    .left(gpui::px(100.0))
                    .top(gpui::px(100.0))
                    .w(gpui::px(200.0))
                    .h(gpui::px(100.0))
                    .child(page_hole(0.0)),
            )
            .into_any_element()
        })
    }

    impl gpui::Render for PanedHoleProbe {
        fn render(
            &mut self,
            window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let slots = PageSlots::collect(&self.host, &WindowId::new("probe"), window, cx)
                .expect("the mock host tracks page slots");
            let chrome = crate::window::chrome::Chrome {
                state: &self.state,
                window: &self.browser,
                look: &self.look,
                p: &self.look.p,
                layout: &self.layout,
                emit: &self.emit,
                host: &self.host,
                ui: &self.ui,
                active: None,
                rename_input: &self.rename,
                sections: &self.sections,
                toast_focus: None,
            };
            let source = crate::window::panes::ChromeSource {
                state: &self.state,
                window: &self.browser,
                sections: &self.sections,
                chrome: &chrome,
            };
            let pane = self.pane.place(&source, &CardSpec, cx);
            div()
                .size_full()
                .relative()
                .child(slots.measure(&TabId::new("page")))
                .child(pane)
        }
    }

    #[gpui::test]
    fn a_deferred_hole_in_a_cached_pane_and_part_is_still_cut_on_the_next_frame(
        cx: &mut gpui::TestAppContext,
    ) {
        let browser =
            crate::tests::support::Browser::open_with(cx, |host| host.enable_page_slots());
        let layout = browser
            .handle
            .read_with(cx, |view, _| {
                *view.layout.as_ref().expect("a laid out window")
            })
            .expect("the window is open");
        let state = browser.state();
        let shown = state
            .window(browser.window.as_str())
            .cloned()
            .expect("the browser window");
        let mock = crate::mock::MockUiHost::new(Arc::new(ardia_state::BrowserStore::in_memory(
            ardia_state::BrowserState::default(),
            ardia_state::IdGen::with_launch("paned-hole"),
        )));
        mock.enable_page_slots();
        let host: Arc<dyn crate::UiHost> = mock.clone();
        let probe = cx.add_window(|_, cx| PanedHoleProbe {
            look: crate::look::Look::new(
                &state,
                browser.window.as_str(),
                gpui::WindowAppearance::Light,
            ),
            host,
            state: Arc::clone(&state),
            browser: shown,
            layout,
            ui: crate::window::chrome::ChromeUi::default(),
            sections: Rc::new(crate::sidebar::model::Sections::default()),
            rename: cx.new(|cx| crate::primitives::text_input::TextInput::new("Name", cx)),
            emit: crate::msg::Emit::new(cx.weak_entity(), PanedHoleProbe::ignore),
            pane: crate::window::panes::PaneSlot::new(card_in_a_part, cx),
        });
        let visual = gpui::VisualTestContext::from_window(probe.into(), cx);
        visual.simulate_resize(gpui::size(gpui::px(800.0), gpui::px(600.0)));
        visual.simulate_scale_factor_change(1.0);
        probe
            .update(cx, |_, window, cx| {
                window.refresh();
                cx.notify();
            })
            .expect("the probe is open");
        cx.run_until_parked();
        let cut = |mock: &crate::mock::MockUiHost| {
            mock.measured_page_holes_for(&TabId::new("page"))
                .iter()
                .any(|hole| hole.frame.width >= 200.0 && hole.frame.height >= 100.0)
        };
        assert!(cut(&mock), "the deferred card in the part cuts its hole");
        for frame in 2..=3 {
            probe
                .update(cx, |_, _, cx| cx.notify())
                .expect("the probe is open");
            cx.run_until_parked();
            assert!(
                cut(&mock),
                "frame {frame}: the pane and part are drawn fresh rather than from their caches, so the hole is still cut"
            );
        }
    }

    #[gpui::test]
    fn a_press_in_the_page_closes_downloads_without_reaching_the_page(
        cx: &mut gpui::TestAppContext,
    ) {
        use ardia_state::windows::Popover;
        let browser = slotted_browser(cx);
        browser.act(
            cx,
            ardia_state::Action::SetPopover {
                window: browser.window.clone(),
                popover: Some(Popover::Downloads),
            },
        );
        browser.redraw(cx);
        cx.run_until_parked();
        assert!(
            browser.host.page_is_inert(&browser.window),
            "open Downloads holds presses away from the page"
        );
        browser.host.press_page(&browser.window);
        cx.run_until_parked();
        browser.redraw(cx);
        cx.run_until_parked();
        assert_eq!(
            browser
                .state()
                .window(browser.window.as_str())
                .and_then(|window| window.chrome.popover.clone()),
            None,
            "a press in the page closes Downloads"
        );
        assert!(
            !browser.host.page_is_inert(&browser.window),
            "the page takes presses again once Downloads is gone"
        );
    }

    #[gpui::test]
    fn a_modal_sheet_covers_the_whole_page_so_the_page_cannot_be_pressed(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::msg::Msg;
        let browser = slotted_browser(cx);
        let page = browser.host.measured_page_slots()[0].1;
        browser
            .handle
            .update(cx, |view, window, cx| {
                view.handle(
                    Msg::People(crate::profiles::layer::PeopleMsg::CreateProfile),
                    window,
                    cx,
                )
            })
            .expect("the window is open");
        browser.redraw(cx);
        cx.run_until_parked();
        let holes = browser.host.measured_page_holes();
        assert!(
            holes.iter().any(|hole| {
                hole.frame.x <= page.x
                    && hole.frame.y <= page.y
                    && hole.frame.x + hole.frame.width >= page.x + page.width
                    && hole.frame.y + hole.frame.height >= page.y + page.height
            }),
            "the sheet's scrim covers {page:?}: {holes:?}"
        );
    }

    #[gpui::test]
    fn the_find_bar_cuts_its_hole_in_the_page_it_searches(cx: &mut gpui::TestAppContext) {
        let browser = slotted_browser(cx);
        let (tab, page) = browser.host.measured_page_slots()[0].clone();
        assert!(browser.host.measured_page_holes_for(&tab).is_empty());
        browser.keys(cx, "cmd-f");
        browser.redraw(cx);
        cx.run_until_parked();
        let holes = browser.host.measured_page_holes_for(&tab);
        assert!(
            holes.iter().any(|hole| {
                hole.frame.x > page.x + page.width / 2.0
                    && hole.frame.y >= page.y
                    && hole.frame.y < page.y + page.height / 3.0
                    && hole.radius > 0.0
            }),
            "the find bar at the page's top right leaves no hole: {holes:?}"
        );
    }

    #[gpui::test]
    fn search_tabs_and_the_icon_picker_close_like_any_other_overlay(cx: &mut gpui::TestAppContext) {
        use crate::msg::Msg;
        let browser = slotted_browser(cx);
        let tab = browser.active();
        browser.new_tab(cx, "https://second.example/");
        let key = browser.window.as_str().to_owned();
        let send = |cx: &mut gpui::TestAppContext, msg: Msg| {
            browser
                .handle
                .update(cx, |view, window, cx| view.handle(msg, window, cx))
                .expect("the window is open");
            browser.redraw(cx);
            cx.run_until_parked();
        };

        send(cx, Msg::command("searchTabs"));
        assert!(crate::sidebar::search_tabs::is_open(&key));
        browser.host.press_page(&browser.window);
        cx.run_until_parked();
        assert!(
            !crate::sidebar::search_tabs::is_open(&key),
            "a press in the page closes Search Tabs"
        );

        send(cx, Msg::command("searchTabs"));
        assert!(crate::sidebar::search_tabs::is_open(&key));
        send(cx, Msg::CloseOverlays);
        assert!(!crate::sidebar::search_tabs::is_open(&key));

        browser
            .handle
            .update(cx, |view, window, cx| {
                crate::sidebar::icon_picker::open(
                    view,
                    crate::sidebar::icon_picker::Target::Tab(tab.clone()),
                    window,
                    cx,
                )
            })
            .expect("the window is open");
        browser.redraw(cx);
        cx.run_until_parked();
        assert!(crate::sidebar::icon_picker::is_open(&key));
        browser.host.press_page(&browser.window);
        cx.run_until_parked();
        assert!(
            !crate::sidebar::icon_picker::is_open(&key),
            "a press in the page closes the icon picker"
        );
    }

    #[gpui::test]
    fn the_tile_letters_editor_cuts_its_hole_and_closes_like_any_other_overlay(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::msg::Msg;
        let browser = slotted_browser(cx);
        let tab = browser.active();
        let key = browser.window.as_str().to_owned();
        crate::sidebar::tile_letters::open(&key, Some(tab));
        browser.redraw(cx);
        cx.run_until_parked();
        assert!(browser.bounds(cx, "tile-letters").is_some());
        assert!(
            browser
                .host
                .measured_page_holes()
                .iter()
                .any(|hole| hole.radius > 0.0),
            "the tile letters editor cuts its rounded hole"
        );
        assert!(browser.host.page_is_inert(&browser.window));
        browser
            .handle
            .update(cx, |view, window, cx| {
                view.handle(Msg::CloseOverlays, window, cx)
            })
            .expect("the window is open");
        cx.run_until_parked();
        assert!(crate::sidebar::tile_letters::open_tab(&key).is_none());
    }

    #[gpui::test]
    fn closing_overlays_cancels_an_open_tab_switcher(cx: &mut gpui::TestAppContext) {
        use crate::msg::Msg;
        use ardia_state::Action;
        let browser = crate::tests::support::Browser::open(cx);
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: ardia_state::settings::SettingsPatch::new()
                    .set("tabSwitcherOrder", "inOrder"),
                from_sync: false,
            },
        );
        let first = browser.active();
        for i in 0..3 {
            browser.new_tab(cx, &format!("https://switch{i}.example/"));
        }
        browser.act(cx, Action::ActivateTab { tab: first.clone() });
        let switcher_keys = {
            let state = browser.state();
            let map = state.shortcut_map(ardia_state::shortcuts::Platform::current());
            crate::keybindings::keystroke(map.primary("tabSwitcher:forward").expect("bound"))
                .expect("typeable")
        };
        gpui::VisualTestContext::from_window(browser.handle.into(), cx)
            .simulate_modifiers_change(gpui::Modifiers::control());
        cx.simulate_keystrokes(browser.handle.into(), &switcher_keys);
        cx.run_until_parked();
        let key = browser.window.as_str().to_owned();
        assert!(crate::sidebar::tab_switcher::is_open(&key));
        browser
            .handle
            .update(cx, |view, window, cx| {
                view.handle(Msg::CloseOverlays, window, cx)
            })
            .expect("the window is open");
        cx.run_until_parked();
        assert!(
            !crate::sidebar::tab_switcher::is_open(&key),
            "closing overlays cancels the tab switcher"
        );
        assert_eq!(browser.active(), first, "a cancelled switch stays put");
    }

    #[test]
    fn notch_rectangles_do_not_merge_and_dense_overlays_stay_bounded() {
        let top = Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(20.0), px(19.0)),
        );
        let strip = Bounds::new(
            gpui::point(px(0.0), px(19.0)),
            gpui::size(px(19.0), px(1.0)),
        );
        let kept = merged_surfaces(vec![(top, px(0.0)), (strip, px(0.0))]);
        assert_eq!(
            kept.len(),
            2,
            "a 1x1 notch must not merge into a 20x20 hole"
        );

        let exact_bottom = Bounds::new(
            gpui::point(px(0.0), px(19.0)),
            gpui::size(px(20.0), px(1.0)),
        );
        let joined = merged_surfaces(vec![(top, px(0.0)), (exact_bottom, px(0.0))]);
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0].0.size, gpui::size(px(20.0), px(20.0)));

        let dense: Vec<Surface> = (0..20_000)
            .map(|index| {
                let col = (index % 200) as f32;
                let row = (index / 200) as f32;
                (
                    Bounds::new(
                        gpui::point(px(col * 10.0), px(row * 10.0)),
                        gpui::size(px(4.0), px(4.0)),
                    ),
                    px(0.0),
                )
            })
            .collect();
        let budgeted = merged_surfaces(dense);
        assert_eq!(budgeted.len(), MAX_SURFACE_HOLES);

        let next = f32::from_bits(1.0_f32.to_bits() + 1);
        let left_piece = Bounds::new(gpui::point(px(0.0), px(0.0)), gpui::size(px(1.0), px(10.0)));
        let right_piece = Bounds::new(
            gpui::point(px(next), px(0.0)),
            gpui::size(px(10.0), px(10.0)),
        );
        assert!(
            !covers_without_gaps(&[left_piece, right_piece]),
            "a one-ulp positive gap must not pass midpoint coverage"
        );
    }
}
