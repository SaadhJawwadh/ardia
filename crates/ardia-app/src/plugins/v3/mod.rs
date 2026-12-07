pub mod discovery;
pub mod env;
pub mod grants;
pub mod host;
pub mod manager;
pub mod manifest;
pub mod ui;

#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub use manager::{Manager, ManagerConfig};

use crate::coordinator::AppCoordinator;

pub const THEME_CHECK: Duration = Duration::from_millis(250);

static THEME_STALE: AtomicBool = AtomicBool::new(true);

pub fn create(coordinator: &Arc<AppCoordinator>, data_dir: &Path, scratch: bool) -> Arc<Manager> {
    let home = super::folders::home_dir();
    let config_dir = super::folders::config_dir_for(data_dir, scratch, home.as_deref());
    Manager::new(
        ManagerConfig {
            data_dir: data_dir.to_path_buf(),
            config_dir,
            isolated: scratch || coordinator.config().background,
            persist_grants: true,
        },
        Arc::new(env::CoordinatorV3Env::new(Arc::downgrade(coordinator))),
        coordinator.plugin_ui.clone(),
    )
}

pub fn start_in_background(manager: &Arc<Manager>) {
    let manager = Arc::clone(manager);
    let spawned = crate::counted::thread_under(
        "ardia-plugins-v3-start",
        crate::counted::token(),
        move || manager.start(),
    );
    if spawned.is_err() {
        log::warn!(target: "ardia_app::plugins::v3", "couldn't start programmable plugins");
    }
}

pub fn window_opened() {
    THEME_STALE.store(true, Ordering::Release);
}

fn focused_palette(
    coordinator: &AppCoordinator,
    cx: &gpui::App,
) -> Option<(ardia_shell::ThemePalette, bool)> {
    let state = coordinator.store().snapshot();
    let window = host::browser::focused_window(&state, false)?;
    let look = ardia_ui::look::Look::new(&state, window.as_str(), cx.window_appearance());
    Some((ardia_ui::shell_widgets::shell_palette(&look.p), look.dark))
}

pub fn install_ui(cx: &mut gpui::App, coordinator: &Arc<AppCoordinator>) {
    let firing = Arc::downgrade(coordinator);
    let fired: ui::CommandFired = Arc::new(move |owner, command| {
        if let Some(manager) = firing.upgrade().and_then(|c| c.plugins_v3()) {
            manager.fire(owner, command);
        }
    });
    ui::install(
        cx,
        &coordinator.plugin_ui,
        coordinator.config().background || coordinator.config().scratch,
        fired,
    );
    let watched = Arc::downgrade(coordinator);
    let watch = coordinator.store().subscribe(
        ardia_state::Interest::Topics(
            ardia_state::Topics::SETTINGS
                | ardia_state::Topics::PROFILES
                | ardia_state::Topics::FOCUS,
        ),
        |_| THEME_STALE.store(true, Ordering::Release),
    );
    cx.spawn(async move |cx| {
        let _watch = watch;
        let mut appearance = None;
        loop {
            cx.background_executor().timer(THEME_CHECK).await;
            let Some(coordinator) = watched.upgrade() else {
                break;
            };
            if coordinator.is_shutting_down() {
                break;
            }
            let Some(manager) = coordinator.plugins_v3() else {
                continue;
            };
            if !manager.has_running() {
                continue;
            }
            let now = cx.update(|cx| cx.window_appearance());
            let changed = appearance.replace(now) != Some(now);
            if !(changed || THEME_STALE.swap(false, Ordering::AcqRel)) {
                continue;
            }
            if let Some((palette, dark)) = cx.update(|cx| focused_palette(&coordinator, cx)) {
                manager.set_theme(palette, dark);
            }
        }
    })
    .detach();
}
