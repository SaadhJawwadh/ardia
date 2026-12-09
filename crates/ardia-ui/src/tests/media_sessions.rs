use std::sync::Arc;
use std::time::Duration;

use ardia_state::{Action, ProfileId, TabId};
use gpui::AppContext as _;
use gpui::{Bounds, Pixels, TestAppContext};

use super::support::MacGlass;

use crate::UiHost;
use crate::media::mini_player::now_ms;
use crate::media::session::NowPlaying;
use crate::media::sidebar_player::{
    CHIP, CHIP_GAP, EXPANDED_HEIGHT, MAX_STACK, MIN_PILL, ROW_HEIGHT, STACK_GAP, STACK_ROW,
    Siblings,
};
use crate::mock::HostCall;
use crate::scale::points;
use crate::tests::support::Browser;

fn titled(title: &str, artist: &str, artwork: Option<&str>) -> NowPlaying {
    NowPlaying::sanitized(&serde_json::json!({
        "title": title,
        "artist": artist,
        "artwork": artwork,
        "playbackState": "playing",
        "position": 30.0,
        "duration": 240.0,
        "playbackRate": 1.0,
        "timestamp": now_ms(),
        "actions": ["play", "pause"],
        "controllable": true,
    }))
    .expect("a report")
}

fn profile(browser: &Browser) -> ProfileId {
    browser
        .state()
        .window(browser.window.as_str())
        .expect("window")
        .profile_id
        .clone()
}

fn primary(browser: &Browser) -> Vec<TabId> {
    browser
        .host
        .sidebar_player_tabs(&browser.window, &profile(browser))
}

fn playing_in_background(
    cx: &mut TestAppContext,
    browser: &Browser,
    count: usize,
    artwork: impl Fn(usize) -> Option<String>,
) -> Vec<TabId> {
    let first = browser.active();
    let now = now_ms();
    let tabs: Vec<TabId> = (0..count)
        .map(|n| {
            let tab = browser.new_tab(cx, &format!("https://media{n}.example.com/play"));
            browser.host.set_now_playing(
                &tab,
                Some(titled(
                    &format!("Song {n}"),
                    &format!("Band {n}"),
                    artwork(n).as_deref(),
                )),
                now + n as f64,
            );
            tab
        })
        .collect();
    browser.act(cx, Action::ActivateTab { tab: first });
    browser.redraw(cx);
    tabs
}

fn leaked(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

fn width(bounds: Bounds<Pixels>) -> f32 {
    points(bounds.size.width)
}

fn height(bounds: Bounds<Pixels>) -> f32 {
    points(bounds.size.height)
}

fn hover(browser: &Browser, cx: &mut TestAppContext, at: gpui::Point<Pixels>) {
    let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, gpui::Modifiers::none());
    visual.run_until_parked();
    for _ in 0..4 {
        crate::sidebar::motion_clock::advance(Duration::from_millis(200));
        browser.redraw(cx);
    }
}

fn png(rgb: [u8; 3]) -> Arc<gpui::Image> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        64,
        36,
        image::Rgba([rgb[0], rgb[1], rgb[2], 255]),
    ))
    .write_to(&mut out, image::ImageFormat::Png)
    .expect("png");
    Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        out.into_inner(),
    ))
}

const ART_TILE: f32 = 28.0;

fn painted_at(browser: &Browser, cx: &mut TestAppContext, bounds: Bounds<Pixels>) -> bool {
    cx.update_window(browser.handle.into(), |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        let scale = window.scale_factor();
        let at = bounds.center().scale(scale);
        window
            .rendered_scene()
            .flatten_groups()
            .polychrome_sprites
            .iter()
            .any(|sprite| {
                sprite.bounds.contains(&at)
                    && (sprite.bounds.size.width.0 / scale - ART_TILE).abs() < 1.0
            })
    })
    .expect("open")
}

#[gpui::test]
fn one_session_keeps_the_single_full_width_pill(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    playing_in_background(cx, &browser, 1, |_| None);
    let group = browser.bounds(cx, "sidebar-player-group").expect("group");
    let card = browser.bounds(cx, "sidebar-player").expect("card");
    assert_eq!(group, card, "with one session the pill is the whole player");
    assert!(near(height(card), ROW_HEIGHT));
    assert!(browser.bounds(cx, "sidebar-player-chip-0").is_none());
    assert!(browser.bounds(cx, "sidebar-player-chips").is_none());
}

#[gpui::test]
fn a_second_session_rests_as_a_chip_beside_the_pill_and_a_click_swaps_them(
    cx: &mut TestAppContext,
) {
    let sharing = super::page_chrome_counts::sharing_on("player-switch");
    let browser = Browser::open(cx);
    let tabs = playing_in_background(cx, &browser, 2, |_| None);
    let order = primary(&browser);
    assert_eq!(order.len(), 2, "both sessions are known");
    assert!(tabs.iter().all(|tab| order.contains(tab)));
    let (older, newer) = (order[1].clone(), order[0].clone());

    let group = browser.bounds(cx, "sidebar-player-group").expect("group");
    let card = browser.bounds(cx, "sidebar-player").expect("card");
    let chip = browser.bounds(cx, "sidebar-player-chip-0").expect("chip");
    assert!(near(height(group), ROW_HEIGHT), "resting, it stays one row");
    assert!(near(width(chip), CHIP) && near(height(chip), CHIP));
    assert!(
        near(points(chip.left() - card.right()), CHIP_GAP),
        "the chip sits one gap right of the pill"
    );
    assert!(near(points(group.right() - chip.right()), 0.0));
    assert!(width(card) >= MIN_PILL - 0.5, "the pill is never crushed");
    assert!(near(points(card.bottom() - chip.bottom()), 0.0));

    browser.click(cx, "sidebar-player-chip-0");
    assert!(
        browser
            .host
            .calls()
            .iter()
            .any(|call| matches!(call, HostCall::ChooseSidebarPlayer(tab) if *tab == older)),
        "the chip asks for its own session"
    );
    assert_eq!(primary(&browser), vec![older.clone(), newer.clone()]);
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "sidebar-player-chip-0").is_some(),
        "the one it replaced takes the chip"
    );
    browser.act(
        cx,
        Action::ActivateTab {
            tab: browser.active(),
        },
    );
    browser.redraw(cx);
    assert_eq!(
        primary(&browser)[0],
        older,
        "the choice holds through later updates"
    );

    browser.click(cx, "sidebar-player-row");
    assert_eq!(
        browser.active(),
        older,
        "the pill now goes to the chosen tab"
    );
    browser.redraw(cx);
    assert_eq!(primary(&browser), vec![newer]);
    assert!(browser.bounds(cx, "sidebar-player-chip-0").is_none());

    let taken = super::page_chrome_counts::taken(&sharing);
    assert_eq!(taken("sidebar_player_session_switches"), 1);
}

#[gpui::test]
fn hovering_unfolds_the_other_sessions_above_the_card_and_a_row_switches(cx: &mut TestAppContext) {
    crate::sidebar::motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    let tabs = playing_in_background(cx, &browser, 2, |_| None);
    let rest = browser.bounds(cx, "sidebar-player").expect("card");
    hover(&browser, cx, rest.center());

    let group = browser.bounds(cx, "sidebar-player-group").expect("group");
    let card = browser.bounds(cx, "sidebar-player").expect("card");
    let row = browser.bounds(cx, "sidebar-player-stack-0").expect("row");
    assert!(near(height(card), EXPANDED_HEIGHT));
    assert!(
        near(width(card), width(group)),
        "open, the card takes the chips' room"
    );
    assert!(
        browser.bounds(cx, "sidebar-player-chip-0").is_none(),
        "the chip folds into the stack"
    );
    assert!(near(height(row), STACK_ROW));
    assert!(near(width(row), width(card)));
    assert!(near(points(card.top() - row.bottom()), STACK_GAP));
    assert!(near(height(group), EXPANDED_HEIGHT + STACK_ROW + STACK_GAP));
    assert!(near(points(group.bottom() - rest.bottom()), 0.0));

    let order = primary(&browser);
    assert_eq!(order.len(), tabs.len());
    browser.click(cx, "sidebar-player-stack-0");
    assert_eq!(primary(&browser), vec![order[1].clone(), order[0].clone()]);
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "sidebar-player-stack-0").is_some(),
        "the card stays open on the chosen session"
    );
    assert!(near(
        height(browser.bounds(cx, "sidebar-player").expect("card")),
        EXPANDED_HEIGHT
    ));
    crate::sidebar::motion_clock::run_freely();
}

#[gpui::test]
fn a_chip_hover_never_opens_the_card(cx: &mut TestAppContext) {
    crate::sidebar::motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    playing_in_background(cx, &browser, 2, |_| None);
    let chip = browser.bounds(cx, "sidebar-player-chip-0").expect("chip");
    hover(&browser, cx, chip.center());
    let card = browser.bounds(cx, "sidebar-player").expect("card");
    assert!(near(height(card), ROW_HEIGHT));
    assert!(browser.bounds(cx, "sidebar-player-stack-0").is_none());
    crate::sidebar::motion_clock::run_freely();
}

#[gpui::test]
fn many_sessions_cap_the_chips_and_the_stack(cx: &mut TestAppContext) {
    crate::sidebar::motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    playing_in_background(cx, &browser, 5, |_| None);
    assert_eq!(primary(&browser).len(), 5);
    let group = browser.bounds(cx, "sidebar-player-group").expect("group");
    let expected = Siblings::of(4, width(group));
    let shown = (0..4)
        .filter(|n| {
            browser
                .bounds(cx, leaked(format!("sidebar-player-chip-{n}")))
                .is_some()
        })
        .count();
    assert_eq!(shown, expected.chips);
    assert_eq!(
        browser.bounds(cx, "sidebar-player-chip-more").is_some(),
        expected.overflow > 0
    );
    let card = browser.bounds(cx, "sidebar-player").expect("card");
    assert!(width(card) >= MIN_PILL - 0.5);
    let chips = browser.bounds(cx, "sidebar-player-chips");
    if let Some(chips) = chips {
        assert!(
            chips.right() <= group.right() + gpui::px(0.5),
            "no clipping"
        );
        assert!(chips.left() > card.right());
    }

    if expected.overflow > 0 {
        let order = primary(&browser);
        browser.click(cx, "sidebar-player-chip-more");
        assert_eq!(
            primary(&browser)[0],
            order[1 + expected.chips],
            "the +N chip brings up the first session not shown as a chip"
        );
        browser.redraw(cx);
    }

    let card = browser.bounds(cx, "sidebar-player").expect("card");
    hover(&browser, cx, card.center());
    let rows = (0..5)
        .filter(|n| {
            browser
                .bounds(cx, leaked(format!("sidebar-player-stack-{n}")))
                .is_some()
        })
        .count();
    assert_eq!(rows, MAX_STACK);
    crate::sidebar::motion_clock::run_freely();
}

fn press(browser: &Browser, cx: &mut TestAppContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).expect("a key");
    let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    visual.simulate_event(gpui::KeyUpEvent { keystroke });
    visual.run_until_parked();
}

fn tab_to(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) -> bool {
    for _ in 0..200 {
        browser
            .handle
            .update(cx, |_, window, cx| window.focus_next(cx))
            .expect("the window is open");
        cx.run_until_parked();
        let (Some(target), Some(ring)) = (
            browser.bounds(cx, selector),
            browser.bounds(cx, "focus-ring"),
        ) else {
            continue;
        };
        if near(points(ring.center().x - target.center().x), 0.0)
            && near(points(ring.center().y - target.center().y), 0.0)
            && width(ring) > width(target)
        {
            return true;
        }
    }
    false
}

#[gpui::test]
fn the_keyboard_reaches_every_chip_and_stack_row_and_enter_or_space_switches(
    cx: &mut TestAppContext,
) {
    crate::sidebar::motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    playing_in_background(cx, &browser, 2, |_| None);
    browser
        .handle
        .update(cx, |view, window, cx| window.focus(&view.focus, cx))
        .expect("the window is open");
    cx.run_until_parked();

    let order = primary(&browser);
    assert!(
        tab_to(&browser, cx, "sidebar-player-chip-0"),
        "focus order reaches the chip"
    );
    press(&browser, cx, "space");
    assert_eq!(
        primary(&browser)[0],
        order[1],
        "Space switches to the chip's session"
    );
    browser.redraw(cx);

    let order = primary(&browser);
    assert!(
        tab_to(&browser, cx, "sidebar-player-chip-0"),
        "the chip stays reachable after a switch"
    );
    press(&browser, cx, "enter");
    assert_eq!(
        primary(&browser)[0],
        order[1],
        "Enter switches to the chip's session"
    );
    browser.redraw(cx);

    playing_in_background(cx, &browser, 3, |_| None);
    let group = browser.bounds(cx, "sidebar-player-group").expect("group");
    let expected = Siblings::of(primary(&browser).len() - 1, width(group));
    assert!(expected.overflow > 0, "five sessions overflow into a count");
    let order = primary(&browser);
    assert!(
        tab_to(&browser, cx, "sidebar-player-chip-more"),
        "focus order reaches the +N chip"
    );
    press(&browser, cx, "enter");
    assert_eq!(primary(&browser)[0], order[1 + expected.chips]);
    browser.redraw(cx);

    let card = browser.bounds(cx, "sidebar-player").expect("card");
    hover(&browser, cx, card.center());
    assert!(browser.bounds(cx, "sidebar-player-chip-more").is_none());
    let order = primary(&browser);
    assert!(
        tab_to(&browser, cx, "sidebar-player-stack-0"),
        "focus order reaches a stack row on the open card"
    );
    press(&browser, cx, "enter");
    assert_eq!(
        primary(&browser)[0],
        order[1],
        "Enter switches to the row's session"
    );
    crate::sidebar::motion_clock::run_freely();
}

fn wait_past_collapse(browser: &Browser, cx: &mut TestAppContext) {
    for _ in 0..4 {
        crate::sidebar::motion_clock::advance(Duration::from_millis(200));
        browser.redraw(cx);
    }
}

fn stays_open(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser.bounds(cx, "sidebar-player-stack-0").is_some()
        && near(
            height(browser.bounds(cx, "sidebar-player").expect("card")),
            EXPANDED_HEIGHT,
        )
}

#[gpui::test]
fn a_focused_stack_row_holds_the_card_open_until_focus_leaves(cx: &mut TestAppContext) {
    crate::sidebar::motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    playing_in_background(cx, &browser, 2, |_| None);
    browser
        .handle
        .update(cx, |view, window, cx| window.focus(&view.focus, cx))
        .expect("the window is open");
    cx.run_until_parked();
    let card = browser.bounds(cx, "sidebar-player").expect("card");
    hover(&browser, cx, card.center());
    assert!(
        tab_to(&browser, cx, "sidebar-player-stack-0"),
        "focus order reaches a stack row on the open card"
    );

    press(&browser, cx, "shift");
    wait_past_collapse(&browser, cx);
    assert!(
        stays_open(&browser, cx),
        "keyboard input drops the pointer hover, but the focused row keeps the stack open"
    );

    let order = primary(&browser);
    press(&browser, cx, "enter");
    assert_eq!(
        primary(&browser)[0],
        order[1],
        "Enter on the held row switches"
    );
    wait_past_collapse(&browser, cx);
    assert!(
        stays_open(&browser, cx),
        "the row keeps focus after a switch"
    );
    press(&browser, cx, "space");
    assert_eq!(
        primary(&browser)[0],
        order[0],
        "Space on the held row switches back"
    );

    browser
        .handle
        .update(cx, |view, window, cx| window.focus(&view.focus, cx))
        .expect("the window is open");
    cx.run_until_parked();
    wait_past_collapse(&browser, cx);
    assert!(
        browser.bounds(cx, "sidebar-player-stack-0").is_none(),
        "once focus leaves, the stack folds away"
    );
    assert!(near(
        height(browser.bounds(cx, "sidebar-player").expect("card")),
        ROW_HEIGHT
    ));
    crate::sidebar::motion_clock::run_freely();
}

fn narrow_sidebar(browser: &Browser, cx: &mut TestAppContext) {
    let width = ardia_theme::layout::SIDEBAR_MIN_WIDTH;
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(crate::msg::Msg::SidebarWidth(width), window, cx);
            view.handle(crate::msg::Msg::SidebarResized, window, cx)
        })
        .expect("the window is open");
    cx.run_until_parked();
    browser.redraw(cx);
}

#[gpui::test]
fn at_the_narrowest_sidebar_the_keyboard_opens_the_stack_and_promotes_a_session(
    cx: &mut TestAppContext,
) {
    crate::sidebar::motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    narrow_sidebar(&browser, cx);
    playing_in_background(cx, &browser, 1, |_| None);
    assert!(
        browser.bounds(cx, "sidebar-player-opener").is_none(),
        "a single session needs no opener"
    );
    playing_in_background(cx, &browser, 2, |_| None);
    let group = browser.bounds(cx, "sidebar-player-group").expect("group");
    let siblings = Siblings::of(primary(&browser).len() - 1, width(group));
    assert_eq!(
        siblings.slots(),
        0,
        "no chip fits beside the pill at 160 pt"
    );
    assert!(browser.bounds(cx, "sidebar-player-chip-0").is_none());
    assert!(browser.bounds(cx, "sidebar-player-chip-more").is_none());
    browser
        .handle
        .update(cx, |view, window, cx| window.focus(&view.focus, cx))
        .expect("the window is open");
    cx.run_until_parked();

    assert!(
        tab_to(&browser, cx, "sidebar-player-opener"),
        "focus order reaches the card when no chip fits"
    );
    wait_past_collapse(&browser, cx);
    assert!(
        stays_open(&browser, cx),
        "the focused card opens its stack without a pointer"
    );

    let order = primary(&browser);
    press(&browser, cx, "enter");
    assert_eq!(
        primary(&browser)[0],
        order[1],
        "Enter promotes the next session"
    );
    wait_past_collapse(&browser, cx);
    assert!(
        stays_open(&browser, cx),
        "the card stays open after a switch"
    );

    let order = primary(&browser);
    assert!(
        tab_to(&browser, cx, "sidebar-player-stack-1"),
        "focus moves on into the open stack"
    );
    wait_past_collapse(&browser, cx);
    press(&browser, cx, "space");
    assert_eq!(
        primary(&browser)[0],
        order[2],
        "Space on a stack row promotes that session"
    );

    browser
        .handle
        .update(cx, |view, window, cx| window.focus(&view.focus, cx))
        .expect("the window is open");
    cx.run_until_parked();
    wait_past_collapse(&browser, cx);
    assert!(
        browser.bounds(cx, "sidebar-player-stack-0").is_none(),
        "once focus leaves, the stack folds away"
    );
    assert!(near(
        height(browser.bounds(cx, "sidebar-player").expect("card")),
        ROW_HEIGHT
    ));
    crate::sidebar::motion_clock::run_freely();
}

#[gpui::test]
fn at_the_narrowest_sidebar_hover_still_opens_and_closes_the_card(cx: &mut TestAppContext) {
    crate::sidebar::motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    narrow_sidebar(&browser, cx);
    playing_in_background(cx, &browser, 2, |_| None);
    let card = browser.bounds(cx, "sidebar-player").expect("card");
    hover(&browser, cx, card.center());
    assert!(stays_open(&browser, cx), "hover opens the card");
    let order = primary(&browser);
    browser.click(cx, "sidebar-player-stack-0");
    assert_eq!(primary(&browser)[0], order[1], "a click still promotes");
    hover(
        &browser,
        cx,
        gpui::point(card.right() + gpui::px(400.0), card.top()),
    );
    assert!(
        browser.bounds(cx, "sidebar-player-stack-0").is_none(),
        "a click never leaves the card held open by focus"
    );
    crate::sidebar::motion_clock::run_freely();
}

#[gpui::test]
fn every_session_can_be_reached_from_the_open_card(cx: &mut TestAppContext) {
    crate::sidebar::motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    let tabs = playing_in_background(cx, &browser, MAX_STACK + 2, |_| None);
    let card = browser.bounds(cx, "sidebar-player").expect("card");
    hover(&browser, cx, card.center());
    let mut led = vec![primary(&browser)[0].clone()];
    for _ in 1..tabs.len() {
        browser.click(cx, "sidebar-player-stack-0");
        browser.redraw(cx);
        led.push(primary(&browser)[0].clone());
    }
    led.sort();
    led.dedup();
    assert_eq!(
        led.len(),
        tabs.len(),
        "stepping through the stack reaches every session, not just the first few"
    );
    crate::sidebar::motion_clock::run_freely();
}

#[gpui::test]
fn closing_the_other_tab_takes_its_chip_away(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tabs = playing_in_background(cx, &browser, 2, |_| None);
    assert!(browser.bounds(cx, "sidebar-player-chip-0").is_some());
    browser.act(
        cx,
        Action::CloseTabs {
            tabs: vec![tabs[0].clone()],
            last_closes_window: false,
        },
    );
    browser.redraw(cx);
    assert!(browser.bounds(cx, "sidebar-player-chip-0").is_none());
    let group = browser.bounds(cx, "sidebar-player-group").expect("group");
    let card = browser.bounds(cx, "sidebar-player").expect("card");
    assert_eq!(group, card);
    assert_eq!(primary(&browser), vec![tabs[1].clone()]);
    browser.act(
        cx,
        Action::CloseTabs {
            tabs: vec![tabs[1].clone()],
            last_closes_window: false,
        },
    );
    browser.redraw(cx);
    assert!(browser.bounds(cx, "sidebar-player-group").is_none());
}

const STACK_ART_TILE: f32 = 22.0;

fn art_side_in(
    browser: &Browser,
    cx: &mut TestAppContext,
    area: Bounds<Pixels>,
    side: f32,
) -> Option<f32> {
    cx.update_window(browser.handle.into(), |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        let scale = window.scale_factor();
        let area = area.scale(scale);
        window
            .painted_quads()
            .iter()
            .filter(|quad| area.contains(&quad.bounds.center()))
            .map(|quad| quad.bounds.size.width.0 / scale)
            .find(|width| (width - side).abs() < 2.0)
    })
    .expect("open")
}

fn held_art_side(
    browser: &Browser,
    cx: &mut TestAppContext,
    target: &'static str,
    side: f32,
) -> (f32, f32) {
    let area = browser.bounds(cx, target).expect(target);
    let rest = art_side_in(browser, cx, area, side).expect("the artwork paints");
    let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(area.center(), None, gpui::Modifiers::none());
    visual.run_until_parked();
    visual.simulate_mouse_down(
        area.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    visual.run_until_parked();
    let held = art_side_in(browser, cx, area, side).expect("the held artwork paints");
    let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_up(
        area.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    visual.run_until_parked();
    browser.redraw(cx);
    (rest, held)
}

#[gpui::test]
fn under_reduce_motion_a_pressed_chip_or_stack_row_keeps_its_size(cx: &mut TestAppContext) {
    crate::sidebar::motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    playing_in_background(cx, &browser, 2, |_| None);
    let away = |card: Bounds<Pixels>| gpui::point(card.right() + gpui::px(400.0), card.top());

    let (rest, held) = held_art_side(&browser, cx, "sidebar-player-chip-0", ART_TILE);
    assert!(
        held < rest - 0.2,
        "with motion on, a held chip shrinks: {rest} -> {held}"
    );
    let card = browser.bounds(cx, "sidebar-player").expect("card");
    hover(&browser, cx, card.center());
    let (rest, held) = held_art_side(&browser, cx, "sidebar-player-stack-0", STACK_ART_TILE);
    assert!(
        held < rest - 0.2,
        "with motion on, a held stack row shrinks: {rest} -> {held}"
    );

    cx.update(|cx| cx.set_reduce_motion(true));
    browser.redraw(cx);
    let (rest, held) = held_art_side(&browser, cx, "sidebar-player-stack-0", STACK_ART_TILE);
    assert!(
        (held - rest).abs() < 0.05,
        "under Reduce Motion a held stack row keeps its size: {rest} -> {held}"
    );
    hover(&browser, cx, away(card));
    let (rest, held) = held_art_side(&browser, cx, "sidebar-player-chip-0", ART_TILE);
    assert!(
        (held - rest).abs() < 0.05,
        "under Reduce Motion a held chip keeps its size: {rest} -> {held}"
    );
    cx.update(|cx| cx.set_reduce_motion(false));
    crate::sidebar::motion_clock::run_freely();
}

#[gpui::test]
fn the_pill_and_chip_show_media_artwork_and_fall_back_to_the_site_icon_without_it(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let address = |n: usize| format!("https://i.ytimg.com/vi/{n}/hqdefault.jpg");
    let tabs = playing_in_background(cx, &browser, 2, |n| Some(address(n)));
    let order = primary(&browser);
    let follower = tabs
        .iter()
        .position(|tab| *tab == order[1])
        .expect("the following session");
    let art = address(follower);
    let pill_art = browser.bounds(cx, "sidebar-player-art").expect("pill art");
    let chip = browser.bounds(cx, "sidebar-player-chip-0").expect("chip");
    assert!(
        !painted_at(&browser, cx, pill_art),
        "artwork not loaded yet: the pill shows the site's icon, not an image"
    );
    assert!(!painted_at(&browser, cx, chip));

    browser.host.set_favicon_image(&art, png([255, 0, 0]));
    browser.redraw(cx);
    assert!(
        !painted_at(&browser, cx, chip),
        "artwork never comes from the favicon cache, which rasters to icon size"
    );

    browser.host.set_media_artwork(&art, png([20, 40, 200]));
    browser.redraw(cx);
    assert!(
        painted_at(&browser, cx, chip),
        "the chip shows its session's artwork"
    );
    assert!(
        !painted_at(&browser, cx, pill_art),
        "a session whose artwork hasn't loaded keeps its site icon"
    );

    browser.click(cx, "sidebar-player-chip-0");
    browser.redraw(cx);
    let pill_art = browser.bounds(cx, "sidebar-player-art").expect("pill art");
    assert!(
        painted_at(&browser, cx, pill_art),
        "promoted, the artwork moves into the pill"
    );
}

#[gpui::test]
fn in_glass_the_chip_is_its_own_round_glass(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    gpui::VisualTestContext::from_window(browser.handle.into(), cx).composite_mac_glass(true);
    crate::look::note_liquid_glass_available(true);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new().set("interfaceStyle", "glass"),
            from_sync: false,
        },
    );
    playing_in_background(cx, &browser, 2, |_| None);
    let chip = browser.bounds(cx, "sidebar-player-chip-0").expect("chip");
    let rounds = cx
        .update_window(browser.handle.into(), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            window
                .rendered_scene()
                .liquid_glass_regions
                .iter()
                .filter(|region| {
                    (region.corner_radius.0 - CHIP / 2.0 * scale).abs() < 0.5
                        && (region.bounds.size.width.0 / scale - CHIP).abs() < 0.5
                })
                .count()
        })
        .expect("open");
    assert_eq!(rounds, 1, "one round glass for the one chip");
    assert!(near(width(chip), CHIP));
}

#[gpui::test]
fn dark_classic_and_across_profiles_still_show_every_session(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new()
                .set("appearance", "dark")
                .set("playingNowAcrossProfiles", true),
            from_sync: false,
        },
    );
    let tabs = playing_in_background(cx, &browser, 2, |_| None);
    browser.act(
        cx,
        Action::CreateProfile {
            name: "Work".into(),
            color: Some(ardia_theme::ProfileColor::Green),
            icon: None,
        },
    );
    browser.redraw(cx);
    browser.settle_rows(cx);
    assert!(browser.bounds(cx, "sidebar-player").is_some());
    assert!(browser.bounds(cx, "sidebar-player-chip-0").is_some());
    let order = primary(&browser);
    assert_eq!(order.len(), tabs.len());
    browser.click(cx, "sidebar-player-chip-0");
    assert_eq!(primary(&browser)[0], order[1]);
}
