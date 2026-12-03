//! Erzeugt die JSON-Schemas unter `schema/`.
//! `cargo run -p vibe-source-protocol --example gen-schema --features schema`
//! Mit `--check` wird nur verglichen (CI): Exit-Code 1, wenn ein Schema veraltet ist.

use std::path::PathBuf;

use schemars::schema_for;
use vibe_source_protocol::*;

fn main() {
    let check = std::env::args().any(|a| a == "--check");
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema");
    std::fs::create_dir_all(&dir).unwrap();
    let schemas = [
        (
            "source.schema.json",
            serde_json::to_value(schema_for!(SourceIndex)).unwrap(),
        ),
        (
            "manifest.schema.json",
            serde_json::to_value(schema_for!(GameManifest)).unwrap(),
        ),
        (
            "token-response.schema.json",
            serde_json::to_value(schema_for!(TokenResponse)).unwrap(),
        ),
        (
            "jwt-claims.schema.json",
            serde_json::to_value(schema_for!(JwtClaims)).unwrap(),
        ),
        (
            "error.schema.json",
            serde_json::to_value(schema_for!(ApiError)).unwrap(),
        ),
    ];
    let mut stale = false;
    for (name, value) in schemas {
        let text = serde_json::to_string_pretty(&value).unwrap() + "\n";
        let path = dir.join(name);
        if check {
            let current = std::fs::read_to_string(&path)
                .unwrap_or_default()
                .replace("\r\n", "\n");
            if current != text {
                eprintln!("veraltet: schema/{name}");
                stale = true;
            }
        } else {
            std::fs::write(&path, text).unwrap();
            println!("geschrieben: schema/{name}");
        }
    }
    if stale {
        eprintln!("→ `cargo run -p vibe-source-protocol --example gen-schema --features schema` ausführen");
        std::process::exit(1);
    }
}
