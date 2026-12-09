use std::sync::{Arc, Weak};

use ardia_ui::host_data::HostTopics;

use crate::control_scope::PerScope;
use crate::coordinator::AppCoordinator;

#[derive(Default)]
struct TrackingState {
    depth: usize,
    coordinators: Vec<Weak<AppCoordinator>>,
}

static TRACKING: PerScope<TrackingState> = PerScope::new();

pub fn install(coordinator: &Arc<AppCoordinator>) {
    let weak = Arc::downgrade(coordinator);
    TRACKING.with(|state| {
        state.coordinators.retain(|entry| entry.strong_count() > 0);
        if !state
            .coordinators
            .iter()
            .any(|entry| Weak::ptr_eq(entry, &weak))
        {
            state.coordinators.push(weak);
        }
    });
    observe();
}

pub fn is_tracking() -> bool {
    TRACKING.with(|state| state.depth > 0)
}

pub(crate) fn note_begin() {
    TRACKING.with(|state| {
        state.depth = state.depth.saturating_add(1);
    });
}

pub(crate) fn note_end() -> bool {
    let (ended, coordinators) = TRACKING.with(|state| {
        state.depth = state.depth.saturating_sub(1);
        let ended = state.depth == 0;
        let coordinators = if ended {
            state.coordinators.retain(|entry| entry.strong_count() > 0);
            state
                .coordinators
                .iter()
                .filter_map(Weak::upgrade)
                .collect()
        } else {
            Vec::new()
        };
        (ended, coordinators)
    });
    if ended {
        for coordinator in coordinators {
            coordinator.signal.emit(HostTopics::MENU_CLOSED);
            coordinator.wake();
        }
    }
    ended
}

#[cfg(target_os = "macos")]
pub fn switcher_keys_held(binding: ardia_state::shortcuts::Modifiers) -> bool {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags};
    let flags = NSEvent::modifierFlags_class();
    ardia_ui::sidebar::tab_switcher::keys_held(
        binding,
        flags.contains(NSEventModifierFlags::Control),
        flags.contains(NSEventModifierFlags::Command),
        flags.contains(NSEventModifierFlags::Option),
    )
}

#[cfg(not(target_os = "macos"))]
pub fn switcher_keys_held(_binding: ardia_state::shortcuts::Modifiers) -> bool {
    true
}

#[cfg(target_os = "macos")]
fn observe() {
    use std::ptr::NonNull;
    use std::sync::Once;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;

    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let center: Option<Retained<AnyObject>> =
            msg_send![class!(NSNotificationCenter), defaultCenter];
        let Some(center) = center else {
            return;
        };
        let nothing: *const AnyObject = std::ptr::null();
        for (notification, began) in [
            ("NSMenuDidBeginTrackingNotification", true),
            ("NSMenuDidEndTrackingNotification", false),
        ] {
            let block = RcBlock::new(move |_: NonNull<AnyObject>| {
                if began {
                    note_begin();
                } else {
                    note_end();
                }
            });
            let name = NSString::from_str(notification);
            let observer: Option<Retained<AnyObject>> = msg_send![
                &*center,
                addObserverForName: &*name,
                object: nothing,
                queue: nothing,
                usingBlock: &*block
            ];
            std::mem::forget(observer);
            std::mem::forget(block);
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn observe() {}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ardia_engine::{BrowserEngine, MockBrowserEngine};
    use ardia_ui::host_data::HostTopics;

    use super::*;
    use crate::control_scope::ControlScope;

    fn test_coordinator() -> Arc<AppCoordinator> {
        let store = Arc::new(ardia_state::BrowserStore::in_memory(
            ardia_state::BrowserState::from_session(
                ardia_state::persistence::session::SessionData::fresh(
                    ardia_state::persistence::session::LoadOptions::default(),
                ),
                1_795_000_000_000,
            ),
            ardia_state::ids::IdGen::with_launch("menu-tracking-test"),
        ));
        let engine: Arc<dyn BrowserEngine> = Arc::new(MockBrowserEngine::started());
        AppCoordinator::new(store, engine, crate::CoordinatorConfig::default())
    }

    #[test]
    fn nested_menu_tracking_stays_active_until_outermost_end() {
        let _scope = ControlScope::isolated();
        let coordinator = test_coordinator();
        let wakes = Arc::new(AtomicUsize::new(0));
        let closed = Arc::new(AtomicUsize::new(0));
        {
            let wakes = Arc::clone(&wakes);
            coordinator.set_waker(move || {
                wakes.fetch_add(1, Ordering::AcqRel);
            });
        }
        wakes.store(0, Ordering::Release);
        let _subscription = {
            let closed = Arc::clone(&closed);
            coordinator
                .signal
                .subscribe(HostTopics::MENU_CLOSED, move |_| {
                    closed.fetch_add(1, Ordering::AcqRel);
                })
        };
        install(&coordinator);
        install(&coordinator);

        assert!(!is_tracking());

        note_begin();
        assert!(is_tracking());
        note_begin();
        assert!(is_tracking());

        assert!(!note_end(), "closing a submenu must keep tracking active");
        assert!(is_tracking());
        assert_eq!(closed.load(Ordering::Acquire), 0);
        assert_eq!(wakes.load(Ordering::Acquire), 0);

        assert!(note_end(), "closing the root menu must finish tracking");
        assert!(!is_tracking());
        assert_eq!(closed.load(Ordering::Acquire), 1);
        assert_eq!(wakes.load(Ordering::Acquire), 1);

        assert!(note_end(), "extra end at depth 0 must saturate cleanly");
        assert!(!is_tracking());
        assert_eq!(closed.load(Ordering::Acquire), 2);
        assert_eq!(wakes.load(Ordering::Acquire), 2);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn notification_center_begin_and_end_drive_tracking_synchronously() {
        use objc2::rc::Retained;
        use objc2::runtime::AnyObject;
        use objc2::{class, msg_send};
        use objc2_foundation::NSString;

        let _scope = ControlScope::isolated();
        let coordinator = test_coordinator();
        let wakes = Arc::new(AtomicUsize::new(0));
        let closed = Arc::new(AtomicUsize::new(0));
        {
            let wakes = Arc::clone(&wakes);
            coordinator.set_waker(move || {
                wakes.fetch_add(1, Ordering::AcqRel);
            });
        }
        wakes.store(0, Ordering::Release);
        let _subscription = {
            let closed = Arc::clone(&closed);
            coordinator
                .signal
                .subscribe(HostTopics::MENU_CLOSED, move |_| {
                    closed.fetch_add(1, Ordering::AcqRel);
                })
        };
        install(&coordinator);

        let post = |name: &str| unsafe {
            let center: Retained<AnyObject> =
                msg_send![class!(NSNotificationCenter), defaultCenter];
            let name = NSString::from_str(name);
            let nothing: *const AnyObject = std::ptr::null();
            let _: () = msg_send![&*center, postNotificationName: &*name, object: nothing];
        };

        assert!(!is_tracking());
        post("NSMenuDidBeginTrackingNotification");
        assert!(is_tracking());
        post("NSMenuDidBeginTrackingNotification");
        assert!(is_tracking());

        post("NSMenuDidEndTrackingNotification");
        assert!(is_tracking());
        assert_eq!(closed.load(Ordering::Acquire), 0);
        assert_eq!(wakes.load(Ordering::Acquire), 0);

        post("NSMenuDidEndTrackingNotification");
        assert!(!is_tracking());
        assert_eq!(closed.load(Ordering::Acquire), 1);
        assert_eq!(wakes.load(Ordering::Acquire), 1);
    }
}
