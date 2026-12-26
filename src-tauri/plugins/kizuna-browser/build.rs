// No JavaScript commands: only the app's Rust code drives this plugin (run_mobile_plugin).
const COMMANDS: &[&str] = &[];

fn main() {
    tauri_plugin::Builder::new(COMMANDS).ios_path("ios").android_path("android").build();
}
