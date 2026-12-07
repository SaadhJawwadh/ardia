use std::sync::Arc;

use ardia_state::docks::{DockEdge, DockOp, Docks};
use ardia_state::{Action, WindowId};
use gpui::{
    AnyElement, App, Context, DragMoveEvent, FontWeight, IntoElement, ParentElement, Render,
    SharedString, Styled, Window, div, prelude::*,
};

use crate::UiHost;
use crate::chrome_slots::{self, DockPanel, SlotId};
use crate::look::Palette;
use crate::scale::px;
use crate::window::layout::{ChromeLayout, Rect};

pub const HEADER: f32 = 28.0;
pub const SPLITTER: f32 = 6.0;

#[derive(Clone)]
pub struct RailPlan {
    pub edge: DockEdge,
    pub rect: Option<Rect>,
    pub panels: Vec<DockPanel>,
    pub active: usize,
}

pub fn plan(docks: &Docks, private: bool) -> Vec<RailPlan> {
    let any_entries = DockEdge::ALL
        .into_iter()
        .any(|edge| chrome_slots::contributed_in(SlotId::dock(edge), private));
    if !chrome_slots::has_dock_panels() && !any_entries {
        return Vec::new();
    }
    let shown = chrome_slots::shown_dock_panels_in(docks, private);
    DockEdge::ALL
        .into_iter()
        .filter_map(|edge| {
            let rail = docks.rail(edge);
            let slot = SlotId::dock(edge);
            if rail.collapsed || chrome_slots::muted(slot) {
                return None;
            }
            let here: Vec<&DockPanel> = shown
                .iter()
                .filter(|(at, _)| *at == edge)
                .map(|(_, panel)| panel)
                .collect();
            if here.is_empty() && !chrome_slots::contributed_in(slot, private) {
                return None;
            }
            let ids: Vec<&str> = here.iter().map(|panel| panel.id.as_ref()).collect();
            let order = rail.ordered(&ids);
            let active_id = rail.active_of(&ids);
            let panels: Vec<DockPanel> = order
                .iter()
                .filter_map(|id| here.iter().find(|panel| panel.id.as_ref() == *id))
                .map(|panel| (*panel).clone())
                .collect();
            let active = panels
                .iter()
                .position(|panel| Some(panel.id.as_ref()) == active_id)
                .unwrap_or(0);
            Some(RailPlan {
                edge,
                rect: None,
                panels,
                active,
            })
        })
        .collect()
}

pub fn reserve(
    plans: &mut [RailPlan],
    docks: &Docks,
    layout: &mut ChromeLayout,
    side_room: f32,
) -> Option<Rect> {
    let mut sizes = [0.0; 4];
    for plan in plans.iter() {
        sizes[edge_slot(plan.edge)] = docks.rail(plan.edge).size_or(plan.edge) as f32;
    }
    let (rects, side) = layout.reserve_docks_and_side_panels(sizes, side_room);
    for plan in plans.iter_mut() {
        plan.rect = rects[edge_slot(plan.edge)];
    }
    side
}

fn edge_slot(edge: DockEdge) -> usize {
    DockEdge::ALL
        .iter()
        .position(|known| *known == edge)
        .unwrap_or(0)
}

#[derive(Clone, Copy)]
struct DockDrag {
    edge: DockEdge,
}

struct DragGhost;

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn dispatch(host: &Arc<dyn UiHost>, window: &WindowId, op: DockOp) {
    host.dispatch(Action::Dock {
        window: window.clone(),
        op,
    });
}

fn dragged_size(edge: DockEdge, event: &DragMoveEvent<DockDrag>) -> f32 {
    let bounds = event.bounds;
    let at = event.event.position;
    let extent = match edge {
        DockEdge::Left => at.x - bounds.left(),
        DockEdge::Right => bounds.right() - at.x,
        DockEdge::Top => at.y - bounds.top(),
        DockEdge::Bottom => bounds.bottom() - at.y,
    };
    crate::scale::points(extent)
}

fn splitter(edge: DockEdge, p: &Palette) -> AnyElement {
    let thin = px(SPLITTER);
    let base = div()
        .id(SharedString::from(format!(
            "dock-splitter-{}",
            edge.as_str()
        )))
        .debug_selector(move || format!("dock-splitter-{}", edge.as_str()))
        .absolute()
        .hover(|style| style.bg(p.divider));
    let placed = match edge {
        DockEdge::Left => base
            .top_0()
            .bottom_0()
            .right(-thin / 2.0)
            .w(thin)
            .cursor_col_resize(),
        DockEdge::Right => base
            .top_0()
            .bottom_0()
            .left(-thin / 2.0)
            .w(thin)
            .cursor_col_resize(),
        DockEdge::Top => base
            .left_0()
            .right_0()
            .bottom(-thin / 2.0)
            .h(thin)
            .cursor_row_resize(),
        DockEdge::Bottom => base
            .left_0()
            .right_0()
            .top(-thin / 2.0)
            .h(thin)
            .cursor_row_resize(),
    };
    placed
        .on_drag(DockDrag { edge }, |_, _, _, cx| cx.new(|_| DragGhost))
        .into_any_element()
}

fn header(plan: &RailPlan, host: &Arc<dyn UiHost>, window: &WindowId, p: &Palette) -> AnyElement {
    let edge = plan.edge;
    div()
        .flex_none()
        .h(px(HEADER))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .px(px(6.0))
        .border_b(px(1.0))
        .border_color(p.divider)
        .children(plan.panels.iter().enumerate().map(|(index, panel)| {
            let selected = index == plan.active;
            let host = Arc::clone(host);
            let window = window.clone();
            let id = panel.id.clone();
            let selector = format!("dock-tab-{}-{}", edge.as_str(), panel.id);
            div()
                .id(SharedString::from(selector.clone()))
                .debug_selector(move || selector)
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .text_size(px(12.0))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if selected { p.text } else { p.text_secondary })
                .when(selected, |tab| tab.bg(p.row_selected))
                .hover(|style| style.bg(p.row_hover))
                .cursor_pointer()
                .child(panel.title.clone())
                .on_click(move |_, _, _| {
                    dispatch(
                        &host,
                        &window,
                        DockOp::Activate {
                            edge,
                            panel: id.to_string(),
                        },
                    )
                })
        }))
        .into_any_element()
}

pub fn rail(
    plan: &RailPlan,
    host: &Arc<dyn UiHost>,
    window: &WindowId,
    p: &Palette,
    radius: f32,
) -> AnyElement {
    let edge = plan.edge;
    let resize_host = Arc::clone(host);
    let resize_window = window.clone();
    let body = plan
        .panels
        .get(plan.active)
        .map(|panel| crate::chrome_slots::Portal::new(panel.view.clone()));
    div()
        .id(SharedString::from(format!("dock-rail-{}", edge.as_str())))
        .debug_selector(move || format!("dock-rail-{}", edge.as_str()))
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .bg(p.card)
        .rounded(px(radius))
        .border_1()
        .border_color(p.card_edge)
        .text_color(p.text)
        .on_drag_move(move |event: &DragMoveEvent<DockDrag>, _, cx: &mut App| {
            let drag = *event.drag(cx);
            if drag.edge != edge {
                return;
            }
            dispatch(
                &resize_host,
                &resize_window,
                DockOp::Resize {
                    edge,
                    size: dragged_size(edge, event),
                },
            );
        })
        .child(header(plan, host, window, p))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_hidden()
                .rounded_b(px(radius))
                .children(body),
        )
        .child(splitter(edge, p))
        .into_any_element()
}

pub fn placed(plan: &RailPlan, element: AnyElement) -> Option<AnyElement> {
    let rect = plan.rect?;
    Some(
        div()
            .absolute()
            .left(px(rect.x))
            .top(px(rect.y))
            .w(px(rect.w))
            .h(px(rect.h))
            .child(element)
            .into_any_element(),
    )
}
