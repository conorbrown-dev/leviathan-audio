//! `cargo xtask bundle <package> [--release]` builds a plugin crate and lays it out as a
//! `.vst3` bundle in `target/bundled/`, the folder shape VST3 hosts expect on each platform.
//!
//! No dependencies, so it adds nothing to the licence picture.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{exit, Command};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("bundle") => {
            let Some(package) = args.get(1) else { usage() };
            let release = args.iter().any(|a| a == "--release");
            if let Err(e) = bundle(package, release) {
                eprintln!("error: {e}");
                exit(1);
            }
        }
        _ => usage(),
    }
}

fn usage() -> ! {
    eprintln!("usage: cargo xtask bundle <package> [--release]");
    exit(2);
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn bundle(package: &str, release: bool) -> Result<(), String> {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut cmd = Command::new(cargo);
    cmd.arg("build").arg("--package").arg(package).arg("--lib");
    if release {
        cmd.arg("--release");
    }
    let status = cmd
        .status()
        .map_err(|e| format!("couldn't run cargo: {e}"))?;
    if !status.success() {
        return Err("build failed".into());
    }

    let root = workspace_root();
    let target = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    let profile = if release { "release" } else { "debug" };
    let lib_name = package.replace('-', "_");
    let built = target.join(profile).join(library_file(&lib_name));
    if !built.exists() {
        return Err(format!("{} wasn't built; is it a cdylib?", built.display()));
    }

    let bundle_name = display_name(package);
    let bundle = target.join("bundled").join(format!("{bundle_name}.vst3"));
    if bundle.exists() {
        fs::remove_dir_all(&bundle).map_err(|e| e.to_string())?;
    }
    let contents = bundle.join("Contents");

    let dest = if cfg!(target_os = "macos") {
        let macos = contents.join("MacOS");
        fs::create_dir_all(&macos).map_err(|e| e.to_string())?;
        fs::write(
            contents.join("Info.plist"),
            info_plist(&bundle_name, package),
        )
        .map_err(|e| e.to_string())?;
        fs::write(contents.join("PkgInfo"), "BNDL????").map_err(|e| e.to_string())?;
        macos.join(&bundle_name)
    } else if cfg!(target_os = "windows") {
        let dir = contents.join(format!("{}-win", arch()));
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        dir.join(format!("{bundle_name}.vst3"))
    } else {
        let dir = contents.join(format!("{}-linux", arch()));
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        dir.join(format!("{bundle_name}.so"))
    };
    fs::copy(&built, &dest).map_err(|e| format!("copying {}: {e}", built.display()))?;
    println!("bundled {}", bundle.display());
    Ok(())
}

fn library_file(lib_name: &str) -> String {
    if cfg!(target_os = "windows") {
        format!("{lib_name}.dll")
    } else if cfg!(target_os = "macos") {
        format!("lib{lib_name}.dylib")
    } else {
        format!("lib{lib_name}.so")
    }
}

/// "leviathan-test-gain" becomes "Leviathan Test Gain".
fn display_name(package: &str) -> String {
    package
        .split(['-', '_'])
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn arch() -> &'static str {
    match env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" if cfg!(target_os = "windows") => "arm64",
        "aarch64" => "aarch64",
        other => other,
    }
}

fn info_plist(name: &str, package: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>English</string>
	<key>CFBundleExecutable</key>
	<string>{name}</string>
	<key>CFBundleIdentifier</key>
	<string>com.leviathan-audio.{package}</string>
	<key>CFBundleName</key>
	<string>{name}</string>
	<key>CFBundlePackageType</key>
	<string>BNDL</string>
	<key>CFBundleSignature</key>
	<string>????</string>
	<key>CFBundleShortVersionString</key>
	<string>{version}</string>
	<key>CFBundleVersion</key>
	<string>{version}</string>
</dict>
</plist>
"#,
        version = env!("CARGO_PKG_VERSION")
    )
}
