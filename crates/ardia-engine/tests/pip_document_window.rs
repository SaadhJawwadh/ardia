#[cfg(target_os = "macos")]
#[test]
fn a_document_pip_window_never_activates_ardia_on_a_press_and_back_to_tab_activates_it() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let headers = std::env::var_os("ARDIACORE_HEADER_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../engine/ardiacore/src/ardia/core/public"));
    let pip = manifest.join("src/macos/pip");
    let mut sources: Vec<_> = std::fs::read_dir(&pip)
        .expect("pip sources")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "mm"))
        .collect();
    sources.sort();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system time")
        .as_nanos();
    let scratch = std::env::temp_dir().join(format!(
        "ardia-pip-document-window-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&scratch).expect("scratch directory");
    let executable = scratch.join("pip-document-window");
    let built = std::process::Command::new("c++")
        .args([
            "-std=c++20",
            "-fobjc-arc",
            "-fobjc-exceptions",
            "-Wall",
            "-Wextra",
            "-Wno-unused-parameter",
            "-Wno-objc-protocol-method-implementation",
            "-Wno-incomplete-implementation",
            "-Werror",
            "-isystem",
        ])
        .arg(&headers)
        .arg("-I")
        .arg(&pip)
        .args(&sources)
        .arg(manifest.join("tests/pip_document_window.mm"))
        .args([
            "-framework",
            "AppKit",
            "-framework",
            "QuartzCore",
            "-framework",
            "ApplicationServices",
            "-o",
        ])
        .arg(&executable)
        .output()
        .expect("c++ runs");
    let ran = built.status.success().then(|| {
        std::process::Command::new(&executable)
            .env("ARDIA_BACKGROUND", "1")
            .output()
    });
    std::fs::remove_dir_all(scratch).expect("remove scratch directory");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let ran = ran.expect("compiled test").expect("test runs");
    assert!(
        ran.status.success(),
        "{}{}",
        String::from_utf8_lossy(&ran.stdout),
        String::from_utf8_lossy(&ran.stderr)
    );
}
