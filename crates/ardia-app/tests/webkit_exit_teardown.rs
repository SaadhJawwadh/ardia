#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    std::process::exit(macos::run());
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicPtr, Ordering};
    use std::time::Duration;

    use ardia_app::webkit::WebKitEvent;
    use ardia_app::webkit::page::{self, PageSpec};
    use ardia_engine::NativeViewHandle;
    use ardia_state::TabId;
    use objc2::rc::{Retained, Weak};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;

    const CHILD_SCRATCH: &str = "ARDIA_WEBKIT_EXIT_TEARDOWN_SCRATCH";
    const PAGE_KEY_PATH: &str = "estimatedProgress";
    const STILL_OBSERVED_AFTER_EXIT: i32 = 41;
    const NOTHING_WAS_OBSERVED: i32 = 42;
    const NO_PAGE_VIEW: i32 = 43;

    static SURVIVORS: AtomicPtr<Vec<Weak<AnyObject>>> = AtomicPtr::new(std::ptr::null_mut());

    unsafe extern "C" {
        fn atexit(callback: extern "C" fn()) -> i32;
        fn _exit(status: i32) -> !;
    }

    fn observed(object: &AnyObject) -> bool {
        let info: *mut c_void = unsafe { msg_send![object, observationInfo] };
        let Some(info) = (unsafe { info.cast::<AnyObject>().as_ref() }) else {
            return false;
        };
        let described: Option<Retained<NSString>> = unsafe { msg_send![info, description] };
        described.is_some_and(|text| text.to_string().contains(PAGE_KEY_PATH))
    }

    extern "C" fn check_after_thread_locals_are_gone() {
        let survivors = SURVIVORS.swap(std::ptr::null_mut(), Ordering::AcqRel);
        let still_observed = if survivors.is_null() {
            0
        } else {
            let survivors = unsafe { Box::from_raw(survivors) };
            survivors
                .iter()
                .filter(|weak| weak.load().is_some_and(|web| observed(&web)))
                .count()
        };
        let status = if still_observed == 0 {
            0
        } else {
            STILL_OBSERVED_AFTER_EXIT
        };
        unsafe { _exit(status) }
    }

    fn pump(slice: Duration) {
        unsafe {
            let run_loop: *mut AnyObject = msg_send![class!(NSRunLoop), currentRunLoop];
            let until: *mut AnyObject =
                msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: slice.as_secs_f64()];
            let _: () = msg_send![run_loop, runUntilDate: until];
        }
    }

    fn spec(tab: &TabId) -> PageSpec {
        PageSpec {
            tab: tab.clone(),
            profile: "exit-teardown".into(),
            private: true,
            url: "about:blank".into(),
            zoom: 1.0,
            muted: true,
            inspectable: false,
            hidden_until_painted: false,
            backdrop: None,
            generation: page::next_generation(),
            sink: Arc::new(|_: TabId, _: WebKitEvent| {}),
        }
    }

    fn weak_web(handle: NativeViewHandle) -> Option<Weak<AnyObject>> {
        let web = unsafe { Retained::retain(handle.0.cast::<AnyObject>()) }?;
        Some(Weak::from_retained(&web))
    }

    fn child(scratch: PathBuf) -> i32 {
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: bool = msg_send![app, setActivationPolicy: 2isize];
        }
        page::set_history_dir(Some(scratch.join("Chromium")));
        let open_tab = TabId::new("exit-teardown-open");
        let retiring_tab = TabId::new("exit-teardown-retiring");
        let open = page::open(spec(&open_tab)).and_then(weak_web);
        let retiring = page::open(spec(&retiring_tab))
            .and_then(|_| page::hold_retiring(&retiring_tab))
            .and_then(weak_web);
        let (Some(open), Some(retiring)) = (open, retiring) else {
            return NO_PAGE_VIEW;
        };
        pump(Duration::from_millis(300));
        let survivors = vec![open, retiring];
        let armed = survivors
            .iter()
            .all(|weak| weak.load().is_some_and(|web| observed(&web)));
        if !armed {
            return NOTHING_WAS_OBSERVED;
        }
        SURVIVORS.store(Box::into_raw(Box::new(survivors)), Ordering::Release);
        unsafe { atexit(check_after_thread_locals_are_gone) };
        0
    }

    pub fn run() -> i32 {
        if let Some(scratch) = std::env::var_os(CHILD_SCRATCH) {
            return child(PathBuf::from(scratch));
        }
        let scratch =
            std::env::temp_dir().join(format!("ardia-webkit-exit-teardown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let _ = std::fs::create_dir_all(&scratch);
        let output = std::env::current_exe().and_then(|exe| {
            Command::new(exe)
                .env(CHILD_SCRATCH, &scratch)
                .env("ARDIA_BACKGROUND", "1")
                .output()
        });
        let _ = std::fs::remove_dir_all(&scratch);
        let output = match output {
            Ok(output) => output,
            Err(error) => {
                eprintln!("FAIL could not start the exiting child: {error}");
                return 1;
            }
        };
        let stderr = String::from_utf8_lossy(&output.stderr);
        let kvo_threw = stderr.contains("key value observers were still registered");
        let verdict = match output.status.code() {
            Some(0) if !kvo_threw => None,
            Some(STILL_OBSERVED_AFTER_EXIT) => Some(
                "a WebKit page view still had KVO observers after thread-local teardown at exit",
            ),
            Some(NOTHING_WAS_OBSERVED) => {
                Some("the page views were never observed, so exit teardown proved nothing")
            }
            Some(NO_PAGE_VIEW) => Some("page::open or page::hold_retiring gave no page view"),
            _ => Some(
                "exit with WebKit pages still open crashed (NSKVODeallocate during TLS teardown)",
            ),
        };
        match verdict {
            None => {
                eprintln!(
                    "ok   exit with open and retiring WebKit pages tears them down without live KVO observers"
                );
                0
            }
            Some(reason) => {
                eprintln!("FAIL {reason} (status {:?})", output.status);
                eprintln!("{stderr}");
                1
            }
        }
    }
}
