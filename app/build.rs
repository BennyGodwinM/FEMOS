//! The gnullvm toolchain used here ships no import libraries for several system
//! DLLs that windowing and OpenGL need (opengl32, gdi32, shell32, advapi32).
//! `tools\make-importlibs.ps1` generates them into `app\winlibs`; this script
//! adds that folder to the linker search path. See app\README.md.
//!
//! It also gives the executable its icon. There is no resource compiler on the
//! build PC, so the script writes the compiled resource file (`.res`) itself
//! from `assets\stressfield.ico`; the LLD linker reads that format directly.

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=winlibs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let dir = manifest.join("winlibs");
    println!("cargo:rustc-link-search=native={}", dir.display());
    let gnullvm = std::env::var("CARGO_CFG_TARGET_ABI").as_deref() == Ok("llvm");
    if gnullvm && !dir.join("libopengl32.a").exists() {
        println!("cargo:warning=import libraries missing: run  powershell -File tools\\make-importlibs.ps1");
    }
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if gnullvm || msvc {
        if let Err(why) = icon_resource(&manifest.join("..").join("assets").join("stressfield.ico"))
        {
            println!("cargo:warning=the executable has no icon: {why}");
        }
    }
}

fn icon_resource(ico: &Path) -> Result<(), String> {
    println!("cargo:rerun-if-changed={}", ico.display());
    let bytes = std::fs::read(ico).map_err(|e| e.to_string())?;
    let res = resource(&bytes).ok_or("assets\\stressfield.ico is not an icon file")?;
    let out =
        PathBuf::from(std::env::var_os("OUT_DIR").ok_or("OUT_DIR is not set")?).join("icon.res");
    std::fs::write(&out, res).map_err(|e| e.to_string())?;
    println!("cargo:rustc-link-arg-bins={}", out.display());
    Ok(())
}

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

/// One resource: header with numeric type and name, then the data padded to 4.
fn entry(out: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    let dword = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
    let word = |out: &mut Vec<u8>, v: u16| out.extend_from_slice(&v.to_le_bytes());
    dword(out, data.len() as u32);
    dword(out, 32);
    word(out, 0xFFFF);
    word(out, kind);
    word(out, 0xFFFF);
    word(out, name);
    dword(out, 0); // data version
    word(out, if kind == 0 { 0 } else { 0x1030 }); // memory flags
    word(out, if kind == 0 { 0 } else { 0x0409 }); // language
    dword(out, 0); // version
    dword(out, 0); // characteristics
    out.extend_from_slice(data);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// Turns the contents of an `.ico` file into a `.res` file holding one icon.
fn resource(ico: &[u8]) -> Option<Vec<u8>> {
    let word = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let dword = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
    if word(0)? != 0 || word(2)? != 1 {
        return None;
    }
    let count = word(4)?;
    let mut out = Vec::new();
    // A .res file starts with an empty entry.
    entry(&mut out, 0, 0, &[]);
    // The group directory is the file's directory with ids in place of offsets.
    let mut group = ico.get(0..6)?.to_vec();
    for i in 0..count {
        let at = 6 + usize::from(i) * 16;
        let (size, offset) = (dword(at + 8)? as usize, dword(at + 12)? as usize);
        let id = i + 1;
        entry(
            &mut out,
            RT_ICON,
            id,
            ico.get(offset..offset.checked_add(size)?)?,
        );
        group.extend_from_slice(ico.get(at..at + 12)?);
        group.extend_from_slice(&id.to_le_bytes());
    }
    entry(&mut out, RT_GROUP_ICON, 1, &group);
    Some(out)
}
