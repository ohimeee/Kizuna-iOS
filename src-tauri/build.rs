fn main() {
    tauri_build::build();
    google_client();
    // Test binaries (`cargo test --lib`) link the dialog plugin, which imports a comctl32 v6
    // function, but only the app's exe carries the manifest that asks for v6, so the tests died
    // at launch with STATUS_ENTRYPOINT_NOT_FOUND (0xC0000139). Delay-loading comctl32 resolves
    // it on the first dialog instead (never, in tests; the app has its manifest by then).
    // Linking the manifest resource into everything instead broke the app exe (duplicate
    // resource, LNK1123).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-arg=/DELAYLOAD:comctl32.dll");
        println!("cargo:rustc-link-lib=delayimp");
    }
}

/// Desktop sync signs in with the Google Cloud "Desktop app" client. `KIZUNA_GOOGLE_CLIENT` is the
/// path to its JSON (kept outside the repository); its id and secret are built in. Without it the
/// build works and sync says it isn't set up. Android needs no client (Play services matches the
/// package and signing key).
fn google_client() {
    println!("cargo:rerun-if-env-changed=KIZUNA_GOOGLE_CLIENT");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "android" || os == "ios" {
        return;
    }
    let Ok(path) = std::env::var("KIZUNA_GOOGLE_CLIENT") else { return };
    println!("cargo:rerun-if-changed={path}");
    let json: serde_json::Value = match std::fs::read_to_string(&path).map(|t| serde_json::from_str(&t)) {
        Ok(Ok(v)) => v,
        _ => panic!("KIZUNA_GOOGLE_CLIENT: couldn't read {path} as JSON"),
    };
    let c = &json["installed"];
    match (c["client_id"].as_str(), c["client_secret"].as_str()) {
        (Some(id), Some(secret)) => {
            println!("cargo:rustc-env=KIZUNA_GOOGLE_CLIENT_ID={id}");
            println!("cargo:rustc-env=KIZUNA_GOOGLE_CLIENT_SECRET={secret}");
        }
        _ => panic!("KIZUNA_GOOGLE_CLIENT: {path} isn't a desktop (installed) client"),
    }
}
