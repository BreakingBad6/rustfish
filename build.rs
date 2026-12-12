use std::path::{Path, PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=assets/rustfish.ico");
    println!("cargo:rerun-if-env-changed=RUSTFISH_ENGINE");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/rustfish.ico");
        resource.set("FileDescription", "RustFish");
        resource.set("ProductName", "RustFish");
        resource.set("FileVersion", env!("CARGO_PKG_VERSION"));
        resource.set("OriginalFilename", "RustFish.exe");
        resource.compile().unwrap();
    }
    if std::env::var_os("CARGO_FEATURE_EMBEDDED_ENGINE").is_some() {
        let engine = std::env::var_os("RUSTFISH_ENGINE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("stockfish")
                    .join("stockfish-windows-x86-64-universal.exe")
            });
        println!(
            "cargo:rustc-env=RUSTFISH_EMBEDDED_ENGINE={}",
            engine.display()
        );
    }
}
