use std::time::Duration;

use ardia_state::windows::Popover;
use ardia_state::{Action, NewTab};
use gpui::{AppContext as _, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};

use super::support::Browser;
use super::usage_sharing::sharing_on;
use crate::UiHost;
use crate::msg::Msg;

fn peeking(browser: &Browser) -> bool {
    browser
        .state()
        .window(browser.window.as_str())
        .expect("window")
        .chrome
        .sidebar_peeking
}

fn hide_sidebar(browser: &Browser, cx: &mut TestAppContext) {
    browser.keys(cx, "cmd-s");
    browser
        .handle
        .update(cx, |view, _, _| view.dock.snap(0.0))
        .expect("open");
    browser.redraw(cx);
}

fn peek_then_leave(
    browser: &Browser,
    cx: &mut TestAppContext,
    while_out: impl FnOnce(&Browser, &mut TestAppContext),
) {
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(Msg::EdgeHover(false), window, cx);
            view.handle(Msg::EdgeHover(true), window, cx);
        })
        .expect("open");
    cx.run_until_parked();
    assert!(peeking(browser));
    while_out(browser, cx);
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(Msg::EdgeHover(false), window, cx);
        })
        .expect("open");
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    browser.redraw(cx);
}

fn settles(browser: &Browser, cx: &mut TestAppContext) {
    browser.redraw(cx);
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    browser.redraw(cx);
}

fn peek_out(browser: &Browser, cx: &mut TestAppContext) {
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(Msg::EdgeHover(false), window, cx);
            view.handle(Msg::EdgeHover(true), window, cx);
            view.peek.snap(1.0);
        })
        .expect("open");
    browser.redraw(cx);
    assert!(peeking(browser));
}

fn put_sidebar_on(browser: &Browser, cx: &mut TestAppContext, side: &str) {
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new().set("sidebarSide", side),
            from_sync: false,
        },
    );
}

fn drag_the_edge_of(
    browser: &Browser,
    cx: &mut TestAppContext,
    panel: &'static str,
    trailing: bool,
    press_outside: bool,
    by: f32,
) {
    let bounds = browser.bounds(cx, panel).expect("the sidebar");
    let handle = browser
        .bounds(cx, "sidebar-resize")
        .expect("the sidebar has a resize edge");
    let edge = if trailing {
        bounds.origin.x
    } else {
        bounds.origin.x + bounds.size.width
    };
    assert!(
        handle.origin.x < edge && handle.origin.x + handle.size.width > edge,
        "the resize edge straddles the sidebar's edge"
    );
    let before = browser.state().settings.sidebar_width;
    let inward = if trailing { 2.0 } else { -2.0 };
    let offset = if press_outside { -inward } else { inward };
    let from = point(edge + px(offset), handle.center().y);
    let to = point(from.x + px(by), from.y);
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(from, None, Modifiers::none());
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_move(
        point(from.x + px(by / 2.0), from.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    visual.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
    let after = browser.state().settings.sidebar_width;
    let grew = if trailing { -by } else { by };
    assert!(
        (after - before - f64::from(grew)).abs() < 1.0,
        "dragging the edge by {by} took the width from {before} to {after}"
    );
    let resized = browser.bounds(cx, panel).expect("the sidebar");
    assert!((f32::from(resized.size.width) - after as f32).abs() < 1.0);
}

fn drag_the_floating_edge(
    browser: &Browser,
    cx: &mut TestAppContext,
    tag: &str,
    side: &str,
    frame: u32,
    by: f32,
) {
    let sharing = sharing_on(tag);
    browser.host.set_native_views(
        browser.active(),
        Some(ardia_engine::NativeViewHandle(
            0x4200_0200 as *mut std::ffi::c_void,
        )),
        None,
    );
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new().set("pageFrame", frame),
            from_sync: false,
        },
    );
    put_sidebar_on(browser, cx, side);
    hide_sidebar(browser, cx);
    peek_out(browser, cx);
    let trailing = side == "right";
    let panel = browser
        .bounds(cx, "peek-sidebar")
        .expect("the floating sidebar");
    let (edge, outward) = if trailing {
        (panel.origin.x, -1.0)
    } else {
        (panel.origin.x + panel.size.width, 1.0)
    };
    let y = panel.center().y;
    assert_eq!(
        cx.hit_test_native_view(browser.handle.into(), point(edge + px(2.0 * outward), y)),
        None,
        "the page doesn't take the pointer on the edge's page-side half, so the resize cursor shows"
    );
    assert!(
        cx.hit_test_native_view(browser.handle.into(), point(edge + px(10.0 * outward), y))
            .is_some(),
        "the page takes the pointer past the edge"
    );
    drag_the_edge_of(browser, cx, "peek-sidebar", trailing, false, by);
    assert!(peeking(browser), "the floating sidebar stayed out");
    drag_the_edge_of(browser, cx, "peek-sidebar", trailing, true, by / 3.0);
    assert!(peeking(browser), "the floating sidebar stayed out");
    assert_eq!(sharing.take_one("sidebar_peek_resizes"), 2);
}

#[gpui::test]
fn dragging_the_floating_left_sidebar_edge_resizes_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    drag_the_floating_edge(&browser, cx, "floating-resize-left", "left", 9, 60.0);
}

#[gpui::test]
fn dragging_the_floating_right_sidebar_edge_resizes_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    drag_the_floating_edge(&browser, cx, "floating-resize-right", "right", 9, -60.0);
}

#[gpui::test]
fn dragging_the_floating_right_sidebar_edge_resizes_it_without_a_page_frame(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    drag_the_floating_edge(
        &browser,
        cx,
        "floating-resize-right-frameless",
        "right",
        0,
        -60.0,
    );
}

#[gpui::test]
fn dragging_the_docked_sidebar_edge_still_resizes_it_on_either_side(cx: &mut TestAppContext) {
    for (side, by) in [("left", -20.0), ("right", 20.0)] {
        let browser = Browser::open(cx);
        put_sidebar_on(&browser, cx, side);
        browser.redraw(cx);
        drag_the_edge_of(&browser, cx, "sidebar", side == "right", false, by);
    }
}

#[gpui::test]
fn double_clicking_the_floating_sidebar_edge_resets_its_width(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    drag_the_floating_edge(&browser, cx, "floating-resize-reset", "left", 9, 60.0);
    assert!(browser.state().settings.sidebar_width > 240.0);
    let handle = browser
        .bounds(cx, "sidebar-resize")
        .expect("the floating sidebar has a resize edge");
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_event(gpui::MouseDownEvent {
        button: MouseButton::Left,
        position: handle.center(),
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    visual.simulate_event(gpui::MouseUpEvent {
        button: MouseButton::Left,
        position: handle.center(),
        modifiers: Modifiers::none(),
        click_count: 2,
    });
    visual.run_until_parked();
    assert_eq!(
        browser.state().settings.sidebar_width,
        f64::from(ardia_theme::layout::DEFAULT_SIDEBAR_WIDTH)
    );
}

#[gpui::test]
fn resizing_the_floating_sidebar_past_its_edge_keeps_it_out(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    hide_sidebar(&browser, cx);
    peek_then_leave(&browser, cx, |browser, cx| {
        browser
            .handle
            .update(cx, |view, window, cx| {
                view.handle(Msg::SidebarWidth(420.0), window, cx);
            })
            .expect("open");
        cx.run_until_parked();
    });
    assert!(peeking(&browser), "the peek closed mid-resize");
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(Msg::SidebarResized, window, cx);
        })
        .expect("open");
    settles(&browser, cx);
    assert!(!peeking(&browser));
}

#[gpui::test]
fn the_downloads_popover_keeps_the_floating_sidebar_out(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    hide_sidebar(&browser, cx);
    peek_then_leave(&browser, cx, |browser, cx| {
        browser.act(
            cx,
            Action::SetPopover {
                window: browser.window.clone(),
                popover: Some(Popover::Downloads),
            },
        );
    });
    assert!(peeking(&browser), "the peek closed under Downloads");
    browser.act(
        cx,
        Action::SetPopover {
            window: browser.window.clone(),
            popover: None,
        },
    );
    settles(&browser, cx);
    assert!(!peeking(&browser));
}

#[gpui::test]
fn site_controls_hold_the_peek_only_with_the_address_field_in_the_sidebar(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::SetPopover {
            window: browser.window.clone(),
            popover: Some(Popover::SiteControls),
        },
    );
    assert!(!browser.view(cx, |view| view.peek_holders().popover));
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new().set("addressBar", "sidebar"),
            from_sync: false,
        },
    );
    browser.redraw(cx);
    assert!(browser.view(cx, |view| view.peek_holders().popover));
}

#[gpui::test]
fn an_empty_window_floats_the_hidden_sidebar_out_and_holds_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    hide_sidebar(&browser, cx);
    assert!(!peeking(&browser));
    let blank = browser
        .host
        .store()
        .dispatch(Action::NewTab {
            window: browser.window.clone(),
            tab: NewTab::default(),
        })
        .expect("a new tab")
        .tab
        .expect("a tab id");
    let first = browser
        .state()
        .view_tabs(browser.window.as_str(), None)
        .iter()
        .find(|t| t.id != blank)
        .map(|t| t.id.clone())
        .expect("the first tab");
    browser.act(
        cx,
        Action::CloseTabs {
            tabs: vec![first],
            last_closes_window: false,
        },
    );
    settles(&browser, cx);
    assert!(
        peeking(&browser),
        "an empty window did not show the sidebar"
    );
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(Msg::EdgeHover(true), window, cx);
            view.handle(Msg::EdgeHover(false), window, cx);
        })
        .expect("open");
    settles(&browser, cx);
    assert!(peeking(&browser), "the empty window's peek closed");
    browser.act(
        cx,
        Action::Navigate {
            tab: blank,
            input: "https://example.com/next".into(),
        },
    );
    settles(&browser, cx);
    assert!(
        !peeking(&browser),
        "the peek stayed after the window got a page"
    );
}

#[gpui::test]
fn the_revealed_sidebar_sits_above_an_open_peek(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let other = browser.active();
    let front = browser.new_tab(cx, "https://under-peek.test/");
    browser.act(cx, Action::ActivateTab { tab: front });
    hide_sidebar(&browser, cx);
    browser.act(
        cx,
        Action::OpenPeek {
            window: browser.window.clone(),
            url: "https://peek-under-sidebar.test".into(),
            source: None,
        },
    );
    browser.open_peek_fully(cx);
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(Msg::EdgeHover(false), window, cx);
            view.handle(Msg::EdgeHover(true), window, cx);
            view.peek.snap(1.0);
        })
        .expect("open");
    browser.redraw(cx);
    assert!(peeking(&browser));
    let row_selector: &'static str = format!("tab-row:{}", other.as_str()).leak();
    let row = browser
        .bounds(cx, row_selector)
        .expect("the other tab's row in the revealed sidebar");
    let overlay = browser.bounds(cx, "peek-overlay").expect("the Peek");
    let inside = gpui::point(row.right() - crate::scale::px(12.), row.center().y);
    assert!(
        overlay.contains(&inside),
        "the row lies over the Peek there: {row:?} {overlay:?}"
    );
    cx.executor().advance_clock(super::support::CLICK_REACH);
    browser.redraw(cx);
    let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_click(inside, gpui::Modifiers::none());
    visual.run_until_parked();
    assert_eq!(
        browser
            .state()
            .active_tab(browser.window.as_str())
            .map(|t| t.id.clone()),
        Some(other),
        "a click on the revealed sidebar's row reaches the row, not the Peek under it"
    );
}

fn peek_hovered(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser
        .handle
        .update(cx, |view, _, _| view.ui.peek_hover)
        .expect("open")
}

fn move_to(browser: &Browser, cx: &mut TestAppContext, at: gpui::Point<gpui::Pixels>) {
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.run_until_parked();
}

#[gpui::test]
fn leaving_the_window_from_the_floating_sidebar_lets_it_close(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let page = browser.bounds(cx, "page").expect("the page").center();
    hide_sidebar(&browser, cx);
    assert!(browser.bounds(cx, "sidebar").is_none());
    move_to(&browser, cx, page);
    move_to(&browser, cx, point(px(1.), page.y));
    assert!(
        peeking(&browser),
        "moving to the edge floats the sidebar out"
    );
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.peek.snap(1.0);
            window.refresh();
            cx.notify();
        })
        .expect("open");
    browser.redraw(cx);
    let inside = browser
        .bounds(cx, "peek-sidebar")
        .expect("the floating sidebar")
        .center();
    move_to(&browser, cx, inside);
    browser.redraw(cx);
    assert!(
        peek_hovered(&browser, cx),
        "the pointer rests on the sidebar"
    );

    crate::sidebar::motion_clock::step_by_hand();
    VisualTestContext::from_window(browser.handle.into(), cx).simulate_event(
        gpui::MouseExitEvent {
            position: inside,
            ..Default::default()
        },
    );
    let mut rehovered = false;
    let step = Duration::from_millis(20);
    for _ in 0..60 {
        crate::sidebar::motion_clock::advance(step);
        cx.executor().advance_clock(step);
        browser.redraw(cx);
        rehovered |= peek_hovered(&browser, cx);
    }
    let closed = !peeking(&browser) && browser.bounds(cx, "peek-sidebar").is_none();
    crate::sidebar::motion_clock::run_freely();
    assert!(
        !rehovered,
        "a repaint after the pointer left the window hovered the floating sidebar again"
    );
    assert!(
        closed,
        "the floating sidebar closes once the pointer leaves the window"
    );
}
struct Uncovered {
    shown: gpui::Bounds<gpui::ScaledPixels>,
    sidebar: gpui::Bounds<gpui::ScaledPixels>,
    handle: gpui::Bounds<gpui::ScaledPixels>,
}

fn shown_page_beside_floating_sidebar(
    cx: &mut TestAppContext,
    side: &str,
    pages_cover_overlays: bool,
) -> Uncovered {
    let browser = Browser::open(cx);
    if pages_cover_overlays {
        browser.host.stack_pages_above_overlays();
    }
    browser.host.set_native_views(
        browser.active(),
        Some(ardia_engine::NativeViewHandle(
            0x4200_0300 as *mut std::ffi::c_void,
        )),
        None,
    );
    put_sidebar_on(&browser, cx, side);
    hide_sidebar(&browser, cx);
    peek_out(&browser, cx);
    let sidebar = browser
        .bounds(cx, "peek-sidebar")
        .expect("the floating sidebar");
    let handle = browser
        .bounds(cx, "sidebar-resize")
        .expect("the floating sidebar's resize edge");
    cx.update_window(browser.handle.into(), |_, window, _| {
        let scene = window.rendered_scene().flatten_groups();
        let page = scene
            .attached_native_views()
            .next()
            .expect("the native page");
        Uncovered {
            shown: page.bounds.intersect(&page.content_mask.bounds),
            sidebar: sidebar.scale(window.scale_factor()),
            handle: handle.scale(window.scale_factor()),
        }
    })
    .expect("the window is open")
}

#[gpui::test]
fn a_page_stacked_above_overlays_shows_only_beside_the_floating_left_sidebar(
    cx: &mut TestAppContext,
) {
    let page = shown_page_beside_floating_sidebar(cx, "left", true);
    assert!(
        !page.shown.is_empty(),
        "the page still shows: {:?}",
        page.shown
    );
    assert!(
        page.shown.left() >= page.sidebar.right(),
        "the page shows only right of the floating sidebar: {:?} {:?}",
        page.shown,
        page.sidebar
    );
}

#[gpui::test]
fn a_page_stacked_above_overlays_shows_only_beside_the_floating_right_sidebar(
    cx: &mut TestAppContext,
) {
    let page = shown_page_beside_floating_sidebar(cx, "right", true);
    assert!(
        !page.shown.is_empty(),
        "the page still shows: {:?}",
        page.shown
    );
    assert!(
        page.shown.right() <= page.sidebar.left(),
        "the page shows only left of the floating sidebar: {:?} {:?}",
        page.shown,
        page.sidebar
    );
}

#[gpui::test]
fn a_page_stacked_above_overlays_leaves_the_floating_sidebar_resize_edge_whole(
    cx: &mut TestAppContext,
) {
    for side in ["left", "right"] {
        let page = shown_page_beside_floating_sidebar(cx, side, true);
        assert!(
            !page.shown.intersects(&page.handle),
            "{side}: a press anywhere on the resize edge reaches the edge, not the page: {:?} {:?}",
            page.shown,
            page.handle
        );
    }
}

#[gpui::test]
fn a_page_with_holes_keeps_its_whole_frame_under_the_floating_sidebar(cx: &mut TestAppContext) {
    let page = shown_page_beside_floating_sidebar(cx, "left", false);
    assert!(
        page.shown.intersects(&page.sidebar),
        "the page's hole, not a clip, uncovers the floating sidebar: {:?} {:?}",
        page.shown,
        page.sidebar
    );
}

type PageSlotFrames = Vec<(ardia_state::TabId, ardia_engine::Rect)>;

fn split_slots_as_the_floating_sidebar_covers_a_pane(
    cx: &mut TestAppContext,
    side: &str,
) -> (
    PageSlotFrames,
    PageSlotFrames,
    gpui::Bounds<gpui::Pixels>,
    gpui::Bounds<gpui::Pixels>,
) {
    let browser = Browser::open(cx);
    browser.host.enable_page_slots();
    browser.host.stack_pages_above_overlays();
    VisualTestContext::from_window(browser.handle.into(), cx)
        .simulate_resize(gpui::size(px(700.0), px(600.0)));
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new()
                .set("pageFrame", 9u8)
                .set("sidebarWidth", 390)
                .set("sidebarSide", side),
            from_sync: false,
        },
    );
    let first = browser.active();
    let second = browser.new_tab(cx, "https://second-pane.test/");
    for (tab, view) in [(&first, 0x4200_0400usize), (&second, 0x4200_0500usize)] {
        browser.host.set_native_views(
            tab.clone(),
            Some(ardia_engine::NativeViewHandle(
                view as *mut std::ffi::c_void,
            )),
            None,
        );
    }
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![first.clone(), second.clone()],
            orientation: ardia_state::model::Orientation::Horizontal,
        },
    );
    let covered = if side == "left" { first } else { second };
    browser.act(cx, Action::ActivateTab { tab: covered });
    hide_sidebar(&browser, cx);
    browser.redraw(cx);
    let before = browser.host.measured_page_slots();
    peek_out(&browser, cx);
    let sidebar = browser
        .bounds(cx, "peek-sidebar")
        .expect("the floating sidebar");
    let split = browser.bounds(cx, "split-view").expect("the split");
    (before, browser.host.measured_page_slots(), sidebar, split)
}

fn assert_split_slots_hold(side: &str, cx: &mut TestAppContext) {
    let (before, during, sidebar, split) =
        split_slots_as_the_floating_sidebar_covers_a_pane(cx, side);
    assert_eq!(
        before.len(),
        2,
        "{side}: both panes are measured: {before:?}"
    );
    let half = split.size.width / 2.0;
    let covers_a_pane = if side == "left" {
        sidebar.right() >= split.left() + half
    } else {
        sidebar.left() <= split.right() - half
    };
    assert!(
        covers_a_pane,
        "{side}: the floating sidebar covers a whole pane: {sidebar:?} {split:?}"
    );
    assert_eq!(
        during, before,
        "{side}: the floating sidebar only changes what is drawn, never a page's slot"
    );
}

#[gpui::test]
fn a_split_pane_under_the_floating_left_sidebar_keeps_its_slot(cx: &mut TestAppContext) {
    assert_split_slots_hold("left", cx);
}

#[gpui::test]
fn a_split_pane_under_the_floating_right_sidebar_keeps_its_slot(cx: &mut TestAppContext) {
    assert_split_slots_hold("right", cx);
}

fn peek_pages_beside_the_floating_sidebar(
    cx: &mut TestAppContext,
    side: &str,
) -> (
    Vec<gpui::Bounds<gpui::ScaledPixels>>,
    gpui::Bounds<gpui::ScaledPixels>,
) {
    let browser = Browser::open(cx);
    browser.host.stack_pages_above_overlays();
    VisualTestContext::from_window(browser.handle.into(), cx)
        .simulate_resize(gpui::size(px(700.0), px(600.0)));
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new()
                .set("sidebarWidth", 390)
                .set("sidebarSide", side),
            from_sync: false,
        },
    );
    let front = browser.new_tab(cx, "https://under-peek.test/");
    browser.act(cx, Action::ActivateTab { tab: front });
    hide_sidebar(&browser, cx);
    browser.act(
        cx,
        Action::OpenPeek {
            window: browser.window.clone(),
            url: "https://peek.example/article".into(),
            source: None,
        },
    );
    let peek = browser
        .state()
        .shown_peek(browser.window.as_str())
        .expect("a shown peek")
        .tab_id
        .clone();
    browser.host.set_native_views(
        peek.clone(),
        Some(ardia_engine::NativeViewHandle(
            0x4200_0700 as *mut std::ffi::c_void,
        )),
        None,
    );
    browser.host.set_retiring_page(
        peek,
        ardia_engine::NativeViewHandle(0x4200_0800 as *mut std::ffi::c_void),
        true,
    );
    browser.open_peek_fully(cx);
    peek_out(&browser, cx);
    let sidebar = browser
        .bounds(cx, "peek-sidebar")
        .expect("the floating sidebar");
    cx.update_window(browser.handle.into(), |_, window, _| {
        let scene = window.rendered_scene().flatten_groups();
        let shown = scene
            .attached_native_views()
            .map(|page| page.bounds.intersect(&page.content_mask.bounds))
            .collect();
        (shown, sidebar.scale(window.scale_factor()))
    })
    .expect("the window is open")
}

#[gpui::test]
fn a_peek_page_and_the_page_it_replaces_both_show_only_beside_the_floating_sidebar(
    cx: &mut TestAppContext,
) {
    for side in ["left", "right"] {
        let (shown, sidebar) = peek_pages_beside_the_floating_sidebar(cx, side);
        assert!(
            shown.len() >= 2,
            "{side}: the arriving and the retiring Peek page are both drawn: {shown:?}"
        );
        for page in shown {
            assert!(!page.is_empty(), "{side}: each page still shows");
            let beside = if side == "left" {
                page.left() >= sidebar.right()
            } else {
                page.right() <= sidebar.left()
            };
            assert!(
                beside,
                "{side}: every Peek page shows only beside the floating sidebar: {page:?} {sidebar:?}"
            );
        }
    }
}

struct HandClock;

impl HandClock {
    fn start() -> Self {
        crate::sidebar::motion_clock::step_by_hand();
        HandClock
    }
}

impl Drop for HandClock {
    fn drop(&mut self) {
        crate::sidebar::motion_clock::run_freely();
    }
}

#[derive(Clone, Copy, Debug)]
struct Drawn {
    page: gpui::Bounds<gpui::ScaledPixels>,
    sidebar: Option<gpui::Bounds<gpui::ScaledPixels>>,
}

fn drawn(browser: &Browser, cx: &mut TestAppContext) -> Drawn {
    browser.redraw(cx);
    let sidebar = browser
        .handle
        .update(cx, |view, _, _| {
            view.chrome_layout().and_then(|layout| layout.peek)
        })
        .expect("open");
    cx.update_window(browser.handle.into(), |_, window, _| {
        let scale = window.scale_factor();
        let scene = window.rendered_scene().flatten_groups();
        let page = scene
            .attached_native_views()
            .next()
            .expect("the native page");
        Drawn {
            page: page.bounds.intersect(&page.content_mask.bounds),
            sidebar: sidebar.map(|rect| {
                gpui::Bounds::new(
                    point(px(rect.x), px(rect.y)),
                    gpui::size(px(rect.w), px(rect.h)),
                )
                .scale(scale)
            }),
        }
    })
    .expect("the window is open")
}

fn tick(browser: &Browser, cx: &mut TestAppContext) -> Drawn {
    let frame = Duration::from_millis(16);
    crate::sidebar::motion_clock::advance(frame);
    cx.executor().advance_clock(frame);
    drawn(browser, cx)
}

fn hover_edge(browser: &Browser, cx: &mut TestAppContext, over: bool) {
    browser
        .handle
        .update(cx, |view, window, cx| {
            if over {
                view.handle(Msg::EdgeHover(false), window, cx);
            }
            view.handle(Msg::EdgeHover(over), window, cx);
        })
        .expect("open");
}

fn floating_page(cx: &mut TestAppContext, side: &str) -> (Browser, Drawn) {
    let browser = Browser::open(cx);
    browser.host.stack_pages_above_overlays();
    browser.host.set_native_views(
        browser.active(),
        Some(ardia_engine::NativeViewHandle(
            0x4200_0700 as *mut std::ffi::c_void,
        )),
        None,
    );
    put_sidebar_on(&browser, cx, side);
    hide_sidebar(&browser, cx);
    let whole = drawn(&browser, cx);
    assert!(whole.sidebar.is_none(), "{side}: the sidebar starts hidden");
    (browser, whole)
}

fn page_shown(cx: &mut TestAppContext, browser: &Browser, shown: bool) {
    cx.set_native_view_placements_shown(browser.handle.into(), shown);
}

fn clear_of(
    side: &str,
    page: gpui::Bounds<gpui::ScaledPixels>,
    sidebar: gpui::Bounds<gpui::ScaledPixels>,
) -> bool {
    if side == "left" {
        page.left() >= sidebar.right()
    } else {
        page.right() <= sidebar.left()
    }
}

#[gpui::test]
fn the_floating_sidebar_waits_for_the_cropped_page_and_never_slides_over_it(
    cx: &mut TestAppContext,
) {
    let _clock = HandClock::start();
    for side in ["left", "right"] {
        let (browser, whole) = floating_page(cx, side);
        page_shown(cx, &browser, false);
        hover_edge(&browser, cx, true);
        let cropped = drawn(&browser, cx);
        assert!(
            cropped.sidebar.is_none(),
            "{side}: the sidebar stays hidden until the cropped page is on screen"
        );
        assert!(
            cropped.page.size.width < whole.page.size.width,
            "{side}: the page is cropped before the sidebar moves: {:?} {:?}",
            cropped.page,
            whole.page
        );
        for _ in 0..4 {
            let late = tick(&browser, cx);
            assert!(
                late.sidebar.is_none(),
                "{side}: a late page commit keeps the sidebar hidden"
            );
            assert_eq!(late.page, cropped.page, "{side}: the crop holds still");
        }
        page_shown(cx, &browser, true);
        let mut slid = Vec::new();
        for _ in 0..30 {
            let frame = tick(&browser, cx);
            assert_eq!(
                frame.page, cropped.page,
                "{side}: the crop never moves while the sidebar slides in"
            );
            if let Some(sidebar) = frame.sidebar {
                assert!(
                    clear_of(side, frame.page, sidebar),
                    "{side}: the page never covers the sliding sidebar: {:?} {:?}",
                    frame.page,
                    sidebar
                );
                slid.push(sidebar.origin.x);
            }
        }
        assert!(slid.len() > 3, "{side}: the sidebar slides in over frames");
        assert!(
            slid.windows(2).any(|pair| pair[0] != pair[1]),
            "{side}: the sidebar moved: {slid:?}"
        );
    }
}

#[gpui::test]
fn a_sidebar_turned_back_partway_keeps_the_crop_until_it_has_slid_away(cx: &mut TestAppContext) {
    let _clock = HandClock::start();
    for side in ["left", "right"] {
        let (browser, whole) = floating_page(cx, side);
        page_shown(cx, &browser, false);
        hover_edge(&browser, cx, true);
        let cropped = drawn(&browser, cx);
        tick(&browser, cx);
        page_shown(cx, &browser, true);
        let mut partway = None;
        for _ in 0..30 {
            let frame = tick(&browser, cx);
            if frame.sidebar.is_some() {
                partway = Some(frame);
                break;
            }
        }
        let partway = partway.expect("the sidebar starts sliding in");
        tick(&browser, cx);
        hover_edge(&browser, cx, false);
        let mut left_page = None;
        for _ in 0..100 {
            let frame = tick(&browser, cx);
            match frame.sidebar {
                Some(sidebar) => {
                    assert_eq!(
                        frame.page, cropped.page,
                        "{side}: the crop holds while the sidebar slides away"
                    );
                    assert!(clear_of(side, frame.page, sidebar));
                }
                None => {
                    left_page = Some(frame.page);
                    break;
                }
            }
        }
        assert_eq!(
            left_page,
            Some(whole.page),
            "{side}: the whole page comes back once the sidebar is gone (turned at {:?})",
            partway.sidebar
        );
    }
}

#[gpui::test]
fn a_sidebar_left_before_the_page_commits_never_shows(cx: &mut TestAppContext) {
    let _clock = HandClock::start();
    let (browser, whole) = floating_page(cx, "right");
    page_shown(cx, &browser, false);
    hover_edge(&browser, cx, true);
    tick(&browser, cx);
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.sidebar_edge.peek.gate.reset();
            view.update_peek(window, cx);
        })
        .expect("open");
    for _ in 0..40 {
        let frame = tick(&browser, cx);
        assert!(frame.sidebar.is_none(), "the sidebar never showed");
        if frame.page == whole.page {
            return;
        }
    }
    panic!("the whole page comes back once the sidebar is no longer wanted");
}

#[gpui::test]
fn a_page_that_never_commits_holds_the_sidebar_only_briefly(cx: &mut TestAppContext) {
    let _clock = HandClock::start();
    let (browser, _) = floating_page(cx, "left");
    page_shown(cx, &browser, false);
    hover_edge(&browser, cx, true);
    drawn(&browser, cx);
    let wait = crate::content::web_slot::PAGE_CROP_WAIT.as_millis() / 16 + 2;
    let mut shown = false;
    for _ in 0..wait + 4 {
        shown |= tick(&browser, cx).sidebar.is_some();
    }
    assert!(
        shown,
        "the sidebar slides in after waiting at most PAGE_CROP_WAIT"
    );
}

#[gpui::test]
fn resizing_the_floating_sidebar_crops_the_page_to_its_widest_once(cx: &mut TestAppContext) {
    let _clock = HandClock::start();
    let (browser, _) = floating_page(cx, "right");
    hover_edge(&browser, cx, true);
    let mut rested = drawn(&browser, cx);
    for _ in 0..30 {
        rested = tick(&browser, cx);
    }
    let sidebar = rested.sidebar.expect("the sidebar is out");
    browser
        .handle
        .update(cx, |view, window, cx| {
            for width in [230.0, 260.0, 290.0] {
                view.handle(Msg::SidebarWidth(width), window, cx);
            }
        })
        .expect("open");
    let dragging = drawn(&browser, cx);
    let dragged = dragging.sidebar.expect("the sidebar is out");
    assert!(dragged.size.width > sidebar.size.width);
    assert!(clear_of("right", dragging.page, dragged));
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(Msg::SidebarWidth(330.0), window, cx);
        })
        .expect("open");
    let wider = drawn(&browser, cx);
    assert_eq!(
        wider.page, dragging.page,
        "the crop holds still while the edge is dragged"
    );
    assert!(clear_of("right", wider.page, wider.sidebar.expect("out")));
}
