//! The gnullvm toolchain used here ships no import libraries for several system
//! DLLs that windowing and OpenGL need (opengl32, gdi32, shell32, advapi32).
//! `tools\make-importlibs.ps1` generates them into `app\winlibs`; this script
//! only adds that folder to the linker search path. See app\README.md.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=winlibs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default()).join("winlibs");
    println!("cargo:rustc-link-search=native={}", dir.display());
    let gnullvm = std::env::var("CARGO_CFG_TARGET_ABI").as_deref() == Ok("llvm");
    if gnullvm && !dir.join("libopengl32.a").exists() {
        println!("cargo:warning=import libraries missing: run  powershell -File tools\\make-importlibs.ps1");
    }
}
