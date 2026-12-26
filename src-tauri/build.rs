fn main() {
    tauri_build::build();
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
