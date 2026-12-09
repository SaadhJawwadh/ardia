use ardia_engine::EngineTabId;
use ardia_state::{BrowserState, TabId};
use serde_json::json;

use crate::control_methods::{eligible_tab, last_focused_eligible};
use crate::coordinator::AppCoordinator;
use crate::engine_cli_counts::STATUS_CALL;

pub const NO_PAGE: i32 = -1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SentActive {
    tab: Option<EngineTabId>,
    chrome_tab: i32,
}

impl Default for SentActive {
    fn default() -> Self {
        SentActive {
            tab: None,
            chrome_tab: NO_PAGE,
        }
    }
}

pub fn shown_tab(state: &BrowserState) -> Option<TabId> {
    let window = last_focused_eligible(state)?;
    let tab = state.active_tab(window.as_str())?;
    (!tab.url.is_empty() && eligible_tab(state, tab.id.as_str())).then(|| tab.id.clone())
}

impl AppCoordinator {
    pub(crate) fn report_cli_active_tab(&self) {
        if !self.on_main_thread() {
            self.post(|coordinator| coordinator.report_cli_active_tab());
            return;
        }
        let Some(engine) = self.engine().filter(|engine| engine.is_started()) else {
            return;
        };
        if !self.program_control_on() {
            return;
        }
        let engine_tab = shown_tab(&self.store().snapshot()).and_then(|tab| self.engine_tab(&tab));
        let sent = self.bridge.lock().cli_active_tab;
        if engine_tab.is_some() && sent.tab == engine_tab {
            return;
        }
        let chrome_tab = engine_tab
            .and_then(|tab| engine.tab_info(tab).ok())
            .filter(|info| !info.closed && info.tab_id >= 0)
            .map_or(NO_PAGE, |info| info.tab_id);
        self.bridge.lock().cli_active_tab = SentActive {
            tab: engine_tab.filter(|_| chrome_tab != NO_PAGE),
            chrome_tab,
        };
        if sent.chrome_tab == chrome_tab {
            return;
        }
        ardia_telemetry::counts::count("cli_active_tab_reports");
        drop(engine.call_service(
            STATUS_CALL,
            "",
            &json!({ "active": chrome_tab }).to_string(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use ardia_engine::BrowserEngine;
    use ardia_engine::mock::MockCall;
    use ardia_state::actions::{Action, NewTab};
    use ardia_state::windows::WindowKind;
    use serde_json::{Value, json};

    use super::*;
    use crate::tab_lifecycle::tests::World;

    fn reported(world: &World) -> Vec<Value> {
        world
            .engine
            .take_calls()
            .into_iter()
            .filter_map(|call| match call {
                MockCall::Service { name, args, .. } if name == STATUS_CALL => {
                    args.get("active").cloned()
                }
                _ => None,
            })
            .collect()
    }

    fn control(world: &World, on: bool) {
        world.engine.set_service_handler(STATUS_CALL, |_, args| {
            let on = args.get("on").and_then(Value::as_bool) == Some(true);
            Ok(json!({ "state": if on { "on" } else { "off" }, "connections": 0, "generation": 1 }))
        });
        world.app.dispatch_quietly(Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new().set("cliControl", on),
            from_sync: false,
        });
        world.pump();
        world.app.poll_parked();
        world.pump();
    }

    fn chrome_tab(world: &World, tab: &TabId) -> i32 {
        world
            .engine
            .tab_info(world.engine_tab(tab))
            .expect("tab info")
            .tab_id
    }

    #[test]
    fn the_selected_web_tab_of_the_focused_window_is_named_to_the_engine_while_control_is_on() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = World::new(1);
        world.engine.take_calls();
        control(&world, true);
        let front = chrome_tab(&world, &world.front);
        assert!(front >= 0);
        assert_eq!(
            reported(&world),
            [json!(front)],
            "/ardia/active names the tab the user is looking at"
        );
        let window = world.app.store().snapshot().window_order[0].clone();
        let hidden = world.hidden[0].clone();
        world.app.dispatch_quietly(Action::ActivateTab {
            tab: hidden.clone(),
        });
        world.pump();
        assert_eq!(reported(&world), [json!(chrome_tab(&world, &hidden))]);
        world.app.dispatch_quietly(Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new().set("showCliPill", false),
            from_sync: false,
        });
        world.pump();
        assert!(
            reported(&world).is_empty(),
            "an unchanged tab isn't sent again"
        );
        world.app.dispatch_quietly(Action::NewTab {
            window,
            tab: NewTab::default(),
        });
        world.pump();
        assert_eq!(
            reported(&world),
            [json!(NO_PAGE)],
            "a New Tab has no page to name"
        );
    }

    fn open_window(world: &World, kind: WindowKind, url: &str) -> TabId {
        world.app.dispatch_quietly(Action::OpenWindow {
            kind,
            profile: None,
            url: Some(url.into()),
            frame: None,
        });
        world.pump();
        let state = world.app.store().snapshot();
        state
            .tabs
            .values()
            .find(|tab| tab.url == url)
            .map(|tab| tab.id.clone())
            .expect("the new window's tab")
    }

    #[test]
    fn the_last_focused_normal_window_names_its_tab_and_a_private_window_is_passed_over() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = World::new(0);
        let first = world.app.store().snapshot().window_order[0].clone();
        world.engine.take_calls();
        control(&world, true);
        assert_eq!(reported(&world), [json!(chrome_tab(&world, &world.front))]);
        let second = open_window(&world, WindowKind::Main, "https://second.example/");
        assert_eq!(
            reported(&world).last(),
            Some(&json!(chrome_tab(&world, &second))),
            "the newly focused window's tab is named once its page is there"
        );
        open_window(&world, WindowKind::Incognito, "https://private.example/");
        assert!(
            reported(&world).is_empty(),
            "a private window never takes the place of the last normal one"
        );
        world
            .app
            .dispatch_quietly(Action::FocusWindow { window: first });
        world.pump();
        assert_eq!(reported(&world), [json!(chrome_tab(&world, &world.front))]);
    }

    #[test]
    fn a_tab_chosen_while_control_was_off_is_named_when_it_comes_back_on() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = World::new(1);
        world.engine.take_calls();
        world.app.report_cli_active_tab();
        world.pump();
        assert!(reported(&world).is_empty(), "control is off");
        control(&world, true);
        assert_eq!(reported(&world), [json!(chrome_tab(&world, &world.front))]);
        control(&world, false);
        control(&world, true);
        assert!(
            reported(&world).is_empty(),
            "the engine still holds the same tab across a restart of its server"
        );
        control(&world, false);
        let hidden = world.hidden[0].clone();
        world.app.dispatch_quietly(Action::ActivateTab {
            tab: hidden.clone(),
        });
        world.pump();
        assert!(
            reported(&world).is_empty(),
            "nothing is sent while control is off"
        );
        control(&world, true);
        assert_eq!(reported(&world), [json!(chrome_tab(&world, &hidden))]);
    }

    #[test]
    fn a_window_with_no_page_sends_nothing_the_engine_does_not_already_know() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let world = World::new(0);
        let window = world.app.store().snapshot().window_order[0].clone();
        world.app.dispatch_quietly(Action::NewTab {
            window,
            tab: NewTab::default(),
        });
        world.pump();
        world.engine.take_calls();
        control(&world, true);
        assert!(
            reported(&world).is_empty(),
            "the engine starts with no tab, so a New Tab needs no report"
        );
    }
}
