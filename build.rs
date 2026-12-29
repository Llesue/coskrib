use std::fs;
use std::path::Path;

fn main() {
    // `rust-embed` needs the folder to exist while compiling. Local frontend
    // builds replace this placeholder with the real Vite output before release
    // builds; the placeholder keeps the markers used by the Rust SEO shell.
    let dist = Path::new("web/dist");
    if !dist.join("index.html").exists() {
        let _ = fs::create_dir_all(dist);
        let _ = fs::write(
            dist.join("index.html"),
            "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"UTF-8\"><title>Writer</title></head><body><div id=\"root\"></div></body></html>",
        );
    }
    // The repository VERSION file is the single source of truth for the app
    // version across the web frontend, Rust health/SEO responses and Android.
    let version = fs::read_to_string("VERSION")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    println!("cargo:rustc-env=WRITER_APP_VERSION={version}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=VERSION");
    println!("cargo:rerun-if-changed=migrations");
}
