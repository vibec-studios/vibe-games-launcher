fn main() {
    // Default-Source kann beim Build per Env überschrieben werden (siehe src/config.rs)
    println!("cargo:rerun-if-env-changed=VIBE_GAMES_DEFAULT_SOURCE");
    println!("cargo:rerun-if-changed=defaults.json");
    tauri_build::build()
}
