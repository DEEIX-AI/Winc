//! Copies built frontend assets from `web/dist` into `OUT_DIR/dist`, or writes minimal
//! fallback assets for non-gateway Rust-only builds when `web/dist` is absent.

use std::path::PathBuf;

const FILES: &[(&str, &str)] = &[
    (
        "index.html",
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\" /><link rel=\"icon\" type=\"image/svg+xml\" href=\"/icon.svg\" /><link rel=\"manifest\" href=\"/manifest.webmanifest\" /><script type=\"module\" crossorigin src=\"/app.js\"></script><link rel=\"stylesheet\" crossorigin href=\"/app.css\"><title>Winc Web</title></head><body><div id=\"app\">Frontend assets not built. Run npm run build in crates/winc-web/web.</div></body></html>",
    ),
    ("app.js", ""),
    ("app.css", ""),
];

fn main() {
    let manifest_dir =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR missing"));
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR missing"));
    let src_dist = manifest_dir.join("web").join("dist");
    let dst_dist = out_dir.join("dist");

    println!("cargo::rerun-if-changed=web/dist");
    println!("cargo::rerun-if-env-changed=WINC_WEB_REQUIRE_WEB_DIST");

    std::fs::create_dir_all(&dst_dist).expect("failed to create OUT_DIR/dist");

    let all_present = FILES.iter().all(|(name, _)| src_dist.join(name).is_file());
    if all_present {
        for (name, _) in FILES {
            std::fs::copy(src_dist.join(name), dst_dist.join(name))
                .unwrap_or_else(|e| panic!("failed to copy web/dist/{name}: {e}"));
        }
        return;
    }

    let profile = std::env::var("PROFILE").unwrap_or_default();
    let require_dist = std::env::var("WINC_WEB_REQUIRE_WEB_DIST").as_deref() == Ok("1");
    if profile == "gateway" || require_dist {
        panic!(
            "crates/winc-web/web/dist is incomplete; run `cd crates/winc-web/web && npm ci && npm run build` before building with --profile gateway"
        );
    }

    for (name, fallback) in FILES {
        std::fs::write(dst_dist.join(name), fallback)
            .unwrap_or_else(|e| panic!("failed to write fallback {name}: {e}"));
    }
}
