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
const RT_VERSION: u16 = 16;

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
    entry(&mut out, RT_VERSION, 1, &version_info());
    Some(out)
}

/// One node of a version resource: length, value length, type, key, value and
/// children, each part starting on a 4-byte boundary.
fn node(key: &str, text: bool, value_len: u16, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let pad = |v: &mut Vec<u8>| {
        while !v.len().is_multiple_of(4) {
            v.push(0);
        }
    };
    let mut out = vec![0, 0];
    out.extend_from_slice(&value_len.to_le_bytes());
    out.extend_from_slice(&u16::from(text).to_le_bytes());
    out.extend(key.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    pad(&mut out);
    out.extend_from_slice(value);
    for child in children {
        pad(&mut out);
        out.extend_from_slice(child);
    }
    let len = (out.len() as u16).to_le_bytes();
    out[..2].copy_from_slice(&len);
    out
}

/// The `VERSIONINFO` block that Explorer shows under Properties > Details, from
/// the package version of the workspace.
fn version_info() -> Vec<u8> {
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    let version = var("CARGO_PKG_VERSION");
    let part = |name: &str| var(name).parse::<u16>().unwrap_or(0);
    let ms = u32::from(part("CARGO_PKG_VERSION_MAJOR")) << 16
        | u32::from(part("CARGO_PKG_VERSION_MINOR"));
    let ls = u32::from(part("CARGO_PKG_VERSION_PATCH")) << 16;
    // Signature, structure version, file and product version, flag mask, flags
    // (pre-release for a suffixed version), OS, type, subtype, date.
    let flags = if var("CARGO_PKG_VERSION_PRE").is_empty() {
        0
    } else {
        2
    };
    let fixed: Vec<u8> = [
        0xFEEF_04BD,
        0x0001_0000,
        ms,
        ls,
        ms,
        ls,
        0x3F,
        flags,
        0x0004_0004,
        1,
        0,
        0,
        0,
    ]
    .iter()
    .flat_map(|v: &u32| v.to_le_bytes())
    .collect();
    let string = |key: &str, value: &str| {
        let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
        let bytes: Vec<u8> = wide.iter().flat_map(|w| w.to_le_bytes()).collect();
        node(key, true, wide.len() as u16, &bytes, &[])
    };
    let strings = [
        string("CompanyName", "BennyGodwinM"),
        string("FileDescription", "Stressfield"),
        string("FileVersion", &version),
        string("InternalName", "stressfield"),
        string(
            "LegalCopyright",
            "Copyright (c) 2026 BennyGodwinM. MIT licence.",
        ),
        string("OriginalFilename", "stressfield.exe"),
        string("ProductName", "Stressfield"),
        string("ProductVersion", &version),
    ];
    let table = node("040904B0", true, 0, &[], &strings);
    let translation = node("Translation", false, 4, &[0x09, 0x04, 0xB0, 0x04], &[]);
    node(
        "VS_VERSION_INFO",
        false,
        fixed.len() as u16,
        &fixed,
        &[
            node("StringFileInfo", true, 0, &[], &[table]),
            node("VarFileInfo", true, 0, &[], &[translation]),
        ],
    )
}
