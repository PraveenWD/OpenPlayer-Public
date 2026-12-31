//! Emit the standalone Windows executable's icon and version information.
//! The icon is the same open ring and play triangle as the Android launcher.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rustc-check-cfg=cfg(open_player_bundled)");
    println!("cargo:rerun-if-env-changed=OPEN_PLAYER_BUNDLE_DIR");
    println!("cargo:rerun-if-changed=Ui/assets/Theme.slint");
    println!("cargo:rerun-if-changed=Ui/assets/open-player.png");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut theme = String::new();
    for line in include_str!("Ui/assets/Theme.slint").lines() {
        let Some(value) = line.trim().strip_prefix("out property <color> ") else {
            continue;
        };
        let (key, hex) = value.split_once(':').unwrap();
        let key = key.trim().replace('-', "_").to_ascii_uppercase();
        let hex = hex.trim().trim_start_matches('#').trim_end_matches(';');
        assert_eq!(hex.len(), 6);
        let rgb = u32::from_str_radix(hex, 16).unwrap();
        theme.push_str(&format!("pub const {key}: u32 = 0x{rgb:06x};\n"));
    }
    fs::write(out.join("theme.rs"), theme).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    if let Some(bundle) = env::var_os("OPEN_PLAYER_BUNDLE_DIR") {
        let dir = PathBuf::from(bundle);
        assert!(dir.is_absolute());
        for library in ["libmpv-2.dll", "MediaInfo.dll"] {
            for ext in ["deflate", "sha256"] {
                let file = dir.join(format!("{library}.{ext}"));
                println!("cargo:rerun-if-changed={}", file.display());
                assert!(file.is_file(), "Missing packaged {library}.{ext}");
            }
        }
        println!("cargo:rustc-cfg=open_player_bundled");
    }
    for source in [
        "Ui/src",
        "licenses",
        "LICENSE",
        "NOTICE.md",
        "Ui/build.mjs",
        "Ui/index.html",
        "Ui/package-lock.json",
        "Ui/assets/open-player.png",
    ] {
        println!("cargo:rerun-if-changed={source}");
    }
    let built = Command::new("node")
        .current_dir("Ui")
        .arg("build.mjs")
        .status();
    assert!(
        built.is_ok_and(|status| status.success()),
        "Cannot bundle the app interface. Install Node and run npm --prefix Ui ci first."
    );
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = version.split('-').next().unwrap().replace('.', ",");
    fs::write(out.join("open.ico"), icon()).unwrap();
    let rc = format!(
        r#"
1 ICON "open.ico"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "CompanyName", "Open Player\0"
   VALUE "FileDescription", "Open Player\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "InternalName", "open-player\0"
   VALUE "OriginalFilename", "OpenPlayer-Windows-x64.exe\0"
   VALUE "ProductName", "Open Player\0"
   VALUE "ProductVersion", "{version}\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#
    );
    fs::write(out.join("version.rc"), rc).unwrap();
    println!("cargo:rerun-if-env-changed=RC");
    let sdk = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap_or_default())
        .join("Windows Kits/10/bin");
    let compiler = env::var_os("RC")
        .map(PathBuf::from)
        .or_else(|| {
            fs::read_dir(sdk)
                .ok()?
                .flatten()
                .map(|entry| entry.path().join("x64/rc.exe"))
                .filter(|path| path.is_file())
                .max()
        })
        .unwrap_or_else(|| PathBuf::from("rc.exe"));
    match Command::new(compiler)
        .current_dir(&out)
        .args(["/nologo", "/fo", "open.res", "version.rc"])
        .status()
    {
        Ok(status) if status.success() => println!(
            "cargo:rustc-link-arg-bin=open-player={}",
            out.join("open.res").display()
        ),
        _ if env::var_os("OPEN_PLAYER_BUNDLE_DIR").is_some() => {
            panic!("Windows SDK resource compiler required for the packaged player")
        }
        _ => println!(
            "cargo:warning=Windows resource compiler unavailable. Building without launcher artwork."
        ),
    }
}

fn icon() -> Vec<u8> {
    // Supply the OS with a prefiltered image for each Windows scale factor.
    // The exact same PNG is embedded in the phone and television resources.
    let mut source = png::Decoder::new(std::io::Cursor::new(include_bytes!(
        "Ui/assets/open-player.png"
    )))
    .read_info()
    .unwrap();
    let mut rgba = vec![0; source.output_buffer_size().unwrap()];
    let frame = source.next_frame(&mut rgba).unwrap();
    assert_eq!(
        (frame.color_type, frame.bit_depth),
        (png::ColorType::Rgba, png::BitDepth::Eight)
    );
    // The transparent square master already has equal padding. Preserve the
    // original colours and rounded corners at every Windows scale.
    assert_eq!(frame.width, frame.height);
    // Include exact 125% and 150% shell sizes to avoid another blurry resize.
    let sizes = [16_u32, 20, 24, 32, 40, 48, 60, 64, 72, 80, 96, 128, 256];
    let mut data = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = vec![];
    for n in sizes {
        let offset = 6 + sizes.len() * 16 + images.len();
        let start = images.len();
        for entry in [40, n, 2 * n, 0x0020_0001, 0, 4 * n * n, 0, 0, 0, 0] {
            images.extend(entry.to_le_bytes());
        }
        // Integrate the alpha-weighted source pixels over each destination
        // pixel. This keeps the fine white edge continuous on small icons.
        let samples = frame.width.div_ceil(n).clamp(2, 32);
        let project = |x: u32, sub: u32| {
            ((2 * (x * samples + sub) + 1) * frame.width / (2 * n * samples)) as usize
        };
        // A bottom-up BGRA DIB followed by a DWORD-aligned transparency mask.
        for y in (0..n).rev() {
            for x in 0..n {
                let mut pixel = [0u32; 4];
                for j in 0..samples {
                    for i in 0..samples {
                        let at = (project(y, j) * frame.width as usize + project(x, i)) * 4;
                        let alpha = rgba[at + 3] as u32;
                        pixel[0] += rgba[at + 2] as u32 * alpha;
                        pixel[1] += rgba[at + 1] as u32 * alpha;
                        pixel[2] += rgba[at] as u32 * alpha;
                        pixel[3] += alpha;
                    }
                }
                let total = pixel[3].max(1);
                images.extend([
                    (pixel[0] / total) as u8,
                    (pixel[1] / total) as u8,
                    (pixel[2] / total) as u8,
                    (pixel[3] / (samples * samples)) as u8,
                ]);
            }
        }
        images.resize(images.len() + (n.div_ceil(32) * 4 * n) as usize, 0);
        data.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        data.extend(((images.len() - start) as u32).to_le_bytes());
        data.extend((offset as u32).to_le_bytes());
    }
    data.extend(images);
    data
}
