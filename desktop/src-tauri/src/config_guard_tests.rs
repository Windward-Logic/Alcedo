//! The free app's IPC grant, read from this package's own files: the
//! capability file, the conf's security block and the build script. Here,
//! not in the library: only this package has a build script, so only its
//! `OUT_DIR` holds the capabilities the build resolved.

/// The capability file, as the build reads it.
const CAPABILITY: &str = include_str!("../capabilities/main.json");

fn capability() -> serde_json::Value {
    serde_json::from_str(CAPABILITY).expect("capabilities/main.json is JSON")
}

fn strings(value: &serde_json::Value) -> Vec<&str> {
    value
        .as_array()
        .expect("a list")
        .iter()
        .map(|item| item.as_str().expect("a name"))
        .collect()
}

#[test]
fn only_the_main_composer_and_message_windows_get_ipc() {
    assert_eq!(
        strings(&capability()["windows"]),
        ["main", "composer-*", "message-*"]
    );
    assert!(
        capability().get("webviews").is_none(),
        "no other webview is named"
    );
    assert!(
        capability().get("remote").is_none(),
        "no remote page gets IPC"
    );
}

#[test]
fn a_composer_or_message_window_may_only_listen_as_the_main_window_does() {
    // The same capability, so it can be no wider: no window, webview or
    // plugin command, and the app's commands are guarded by origin.
    assert_eq!(
        strings(&capability()["permissions"]),
        ["core:event:allow-listen", "core:event:allow-unlisten"]
    );
}

/// What the app's pages are granted today, the whole file. Widening it
/// (a permission, a window, a remote URL, a platform) is a review, not an
/// accident: change this test with it.
#[test]
fn the_capability_grants_exactly_what_it_grants_today() {
    assert_eq!(
        capability(),
        serde_json::json!({
            "$schema": "../gen/schemas/desktop-schema.json",
            "identifier": "main",
            "description": capability()["description"],
            "windows": ["main", "composer-*", "message-*"],
            "permissions": ["core:event:allow-listen", "core:event:allow-unlisten"],
        })
    );
}

/// The capabilities the build resolved and compiled into the app
/// (`tauri-build` copies them to `OUT_DIR`): this one file, as it is.
#[test]
fn no_other_capability_reaches_the_build() {
    let resolved: serde_json::Value =
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/capabilities.json")))
            .expect("the resolved capabilities are JSON");
    let mut main = capability();
    let main_object = main.as_object_mut().expect("an object");
    main_object.remove("$schema");
    main_object.insert("local".to_string(), serde_json::Value::Bool(true));
    assert_eq!(resolved, serde_json::json!({ "main": main }));

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let files: Vec<String> = std::fs::read_dir(dir.join("capabilities"))
        .expect("the capabilities folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        files,
        ["main.json"],
        "the build reads every file in the folder"
    );
    assert!(
        !dir.join("permissions").exists(),
        "no app permission files: an app ACL manifest changes how Tauri checks app commands"
    );
}

/// `tauri.conf.json` can also grant: inline capabilities, the asset
/// protocol's file scope, a weaker pattern. Its security block holds the
/// page's policy and the frozen prototype only.
#[test]
fn the_config_grants_nothing_beside_the_capability_file() {
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
    let security = config["app"]["security"]
        .as_object()
        .expect("a security block");
    let keys: Vec<&str> = security.keys().map(String::as_str).collect();
    assert_eq!(keys, ["csp", "freezePrototype"]);
    assert_eq!(
        config["app"]["windows"],
        serde_json::json!([]),
        "windows come from Rust"
    );
    assert!(config["app"].get("withGlobalTauri").is_none());
    assert_eq!(
        include_str!("../build.rs").trim(),
        "fn main() {\n    tauri_build::build()\n}",
        "no app manifest or other capability folder in the build script"
    );
}
