// Build script: draws the icon (assets, the integration's brand folder, and the .ico for the exe), compiles the
// Slint UI, and on Windows embeds the icon, version info and manifest.

#[allow(dead_code)]
mod icon {
    include!("src/core/icon.rs");
}

use std::io::Write;
use std::path::PathBuf;

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn png(size: u32, argb: &[u32]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((size * (size * 4 + 1)) as usize);
    for y in 0..size {
        raw.push(0u8);
        for x in 0..size {
            let p = argb[(y * size + x) as usize];
            raw.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]);
        }
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(&raw).unwrap();
    let idat = z.finish().unwrap();
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut chunk = |kind: &[u8], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut c = kind.to_vec();
        c.extend_from_slice(data);
        out.extend_from_slice(&c);
        out.extend_from_slice(&crc32(&c).to_be_bytes());
    };
    let mut ihdr = vec![];
    ihdr.extend_from_slice(&size.to_be_bytes());
    ihdr.extend_from_slice(&size.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &idat);
    chunk(b"IEND", &[]);
    out
}

fn write_if_changed(path: &std::path::Path, data: &[u8]) {
    if std::fs::read(path).ok().as_deref() != Some(data) {
        std::fs::write(path, data).unwrap();
    }
}

fn main() {
    println!("cargo:rerun-if-changed=src/core/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets = manifest_dir.join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    let png_of = |s: u32| png(s, &icon::render_icon(&icon::ICONS[0], s, None));
    write_if_changed(&assets.join("windowsill.svg"), icon::svg_file(&icon::ICONS[0]).as_bytes());
    // Home Assistant shows these beside the integration
    let brand = manifest_dir.join("custom_components/windowsill/brand");
    if brand.exists() {
        write_if_changed(&brand.join("icon.png"), &png_of(256));
        write_if_changed(&brand.join("icon@2x.png"), &png_of(512));
    }

    slint_build::compile("ui/app.slint").expect("Slint UI");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let ico = out.join("windowsill.ico");
        let file = icon::ico_file(&icon::ICONS[0], &icon::ICO_SIZES, &png_of(256));
        std::fs::write(&ico, &file).unwrap();
        write_if_changed(&assets.join("windowsill.ico"), &file);
        let manifest = out.join("windowsill.manifest");
        std::fs::write(&manifest, MANIFEST).unwrap();
        let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
        let nums: Vec<u32> = ver.split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
        let (a, b, c) = (nums[0], nums.get(1).copied().unwrap_or(0), nums.get(2).copied().unwrap_or(0));
        let esc = |p: &std::path::Path| p.display().to_string().replace('\\', "\\\\");
        let rc = |desc: &str, exe: &str| {
            format!(
                r#"#include <winver.h>
1 ICON "{ico}"
1 24 "{man}"
VS_VERSION_INFO VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "Zehner Software"
      VALUE "FileDescription", "{desc}"
      VALUE "FileVersion", "{ver}"
      VALUE "ProductName", "Windowsill"
      VALUE "ProductVersion", "{ver}"
      VALUE "InternalName", "{desc}"
      VALUE "OriginalFilename", "{exe}"
      VALUE "LegalCopyright", "MIT licence"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
                ico = esc(&ico),
                man = esc(&manifest),
            )
        };
        for (bin, desc, exe) in [("windowsill", "Windowsill", "Windowsill.exe"), ("windowsill-service", "Windowsill background service", "windowsill-service.exe")] {
            let path = out.join(format!("{bin}.rc"));
            std::fs::write(&path, rc(desc, exe)).unwrap();
            let _ = embed_resource::compile_for(&path, [bin], embed_resource::NONE);
        }
        // (it is started as an administrator from a folder that others can write to: libraries only from Windows)
        println!("cargo:rustc-link-arg-bin=windowsill-service=/DEPENDENTLOADFLAG:0x800");
    }
}

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity type="win32" name="Windowsill" version="1.0.0.0"/>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security>
  </trustInfo>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </asmv3:windowsSettings>
  </asmv3:application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application>
  </compatibility>
</assembly>
"#;
