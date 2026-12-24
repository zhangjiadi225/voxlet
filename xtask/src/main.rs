//! Cross-platform packaging automation modeled after `longbridge/nsh`:
//! - `cargo xtask package-ios`     -> Builds `VoxletKit.xcframework` (isolating Rust unwind metadata in a dynamic framework!)
//! - `cargo xtask package-android` -> Builds `libvoxlet_ffi.so` slices into `native/android` for `voxlet.aar`
//! - `cargo xtask package-web`     -> Compiles `wasm32-unknown-unknown` + `wasm-bindgen` into `packages/web/wasm`

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn run(cmd: &mut Command) -> Result<(), String> {
    println!("+ {:?}", cmd);
    let status = cmd.status().map_err(|e| format!("failed to spawn: {e}"))?;
    if !status.success() {
        return Err(format!("command exited with {status}"));
    }
    Ok(())
}

/// Packages `VoxletKit.xcframework` (`ios-arm64` + `ios-arm64-simulator`) as a dynamic framework.
///
/// Follows the exact DWARF unwind isolation pattern proven in `cherry-studio-app/modules/nsh-transcript`:
/// linking `libvoxlet_ffi.a` + `VoxletKit.swift` into `@rpath/VoxletKit.framework/VoxletKit` via
/// `swiftc -emit-library -Xlinker -all_load` gives Rust its own unwind table without colliding
/// with React Native Hermes compact unwind metadata on the iOS Simulator!
fn package_ios() -> Result<(), String> {
    let root = repo_root();
    let stage = root.join("target/xtask-ios");
    if stage.exists() {
        fs::remove_dir_all(&stage).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&stage).map_err(|e| e.to_string())?;

    let slices = [
        (
            "aarch64-apple-ios",
            "iphoneos",
            "arm64-apple-ios17.0",
            "arm64-apple-ios",
            "device",
        ),
        (
            "aarch64-apple-ios-sim",
            "iphonesimulator",
            "arm64-apple-ios17.0-simulator",
            "arm64-apple-ios-simulator",
            "sim",
        ),
    ];

    let swift_src = root.join("native/ios/VoxletKit.swift");
    let mut framework_paths = Vec::new();

    for (rust_target, sdk, swift_target, module_triple, dir_tag) in slices {
        run(Command::new("cargo")
            .current_dir(&root)
            .args(["build", "--release", "-p", "voxlet-ffi", "--target", rust_target]))?;

        let static_lib = root
            .join("target")
            .join(rust_target)
            .join("release/libvoxlet_ffi.a");

        let fw_dir = stage.join(dir_tag).join("VoxletKit.framework");
        let mod_dir = fw_dir.join("Modules/VoxletKit.swiftmodule");
        fs::create_dir_all(&mod_dir).map_err(|e| e.to_string())?;

        let bin_out = fw_dir.join("VoxletKit");
        let swiftmod_out = mod_dir.join(format!("{module_triple}.swiftmodule"));
        let swiftiface_out = mod_dir.join(format!("{module_triple}.swiftinterface"));

        run(Command::new("xcrun").args([
            "--sdk",
            sdk,
            "swiftc",
            "-emit-library",
            "-emit-module",
            "-emit-module-interface-path",
            swiftiface_out.to_str().unwrap(),
            "-emit-module-path",
            swiftmod_out.to_str().unwrap(),
            "-enable-library-evolution",
            "-language-mode",
            "5",
            "-module-name",
            "VoxletKit",
            "-target",
            swift_target,
            "-O",
            swift_src.to_str().unwrap(),
            "-Xlinker",
            "-install_name",
            "-Xlinker",
            "@rpath/VoxletKit.framework/VoxletKit",
            "-Xlinker",
            "-all_load",
            static_lib.to_str().unwrap(),
            "-framework",
            "UIKit",
            "-framework",
            "Metal",
            "-framework",
            "QuartzCore",
            "-lc++",
            "-o",
            bin_out.to_str().unwrap(),
        ]))?;

        let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>VoxletKit</string>
  <key>CFBundleIdentifier</key><string>dev.voxlet.VoxletKit</string>
  <key>CFBundleName</key><string>VoxletKit</string>
  <key>CFBundlePackageType</key><string>FMWK</string>
  <key>CFBundleShortVersionString</key><string>0.2.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>MinimumOSVersion</key><string>17.0</string>
</dict>
</plist>
"#;
        fs::write(fw_dir.join("Info.plist"), plist).map_err(|e| e.to_string())?;
        framework_paths.push(fw_dir);
    }

    let out_xcf = root.join("packages/react-native/.cache/ios/VoxletKit.xcframework");
    if out_xcf.exists() {
        fs::remove_dir_all(&out_xcf).map_err(|e| e.to_string())?;
    }
    if let Some(p) = out_xcf.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }

    let mut xcf_cmd = Command::new("xcodebuild");
    xcf_cmd.arg("-create-xcframework");
    for fw in &framework_paths {
        xcf_cmd.arg("-framework").arg(fw);
    }
    xcf_cmd.arg("-output").arg(&out_xcf);
    run(&mut xcf_cmd)?;

    println!("Packaged iOS framework -> {}", out_xcf.display());
    Ok(())
}

fn package_web() -> Result<(), String> {
    let root = repo_root();
    run(Command::new("cargo").current_dir(&root).args([
        "build",
        "--release",
        "-p",
        "voxlet-ffi",
        "--target",
        "wasm32-unknown-unknown",
    ]))?;

    let wasm_in = root.join("target/wasm32-unknown-unknown/release/voxlet_ffi.wasm");
    let out_dir = root.join("packages/web/wasm");
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;

    // Check if `wasm-bindgen` CLI is installed; if present, emit full JS/TS glue!
    if Command::new("wasm-bindgen").arg("--version").output().is_ok() {
        run(Command::new("wasm-bindgen").args([
            "--target",
            "web",
            "--out-dir",
            out_dir.to_str().unwrap(),
            wasm_in.to_str().unwrap(),
        ]))?;
        println!("Generated wasm-bindgen web package -> {}", out_dir.display());
    } else {
        fs::copy(&wasm_in, out_dir.join("voxlet_ffi.wasm")).map_err(|e| e.to_string())?;
        println!(
            "Compiled raw WASM binary -> {} (install `wasm-bindgen-cli` to regenerate JS glue)",
            out_dir.join("voxlet_ffi.wasm").display()
        );
    }
    Ok(())
}

fn package_android() -> Result<(), String> {
    let root = repo_root();
    let targets = [
        ("aarch64-linux-android", "arm64-v8a"),
        ("x86_64-linux-android", "x86_64"),
    ];
    for (rust_target, abi_dir) in targets {
        run(Command::new("cargo").current_dir(&root).args([
            "build",
            "--release",
            "-p",
            "voxlet-ffi",
            "--target",
            rust_target,
        ]))?;
        let so_src = root
            .join("target")
            .join(rust_target)
            .join("release/libvoxlet_ffi.so");
        let dst_dir = root.join("native/android/src/main/jniLibs").join(abi_dir);
        fs::create_dir_all(&dst_dir).map_err(|e| e.to_string())?;
        fs::copy(&so_src, dst_dir.join("libvoxlet_ffi.so")).map_err(|e| e.to_string())?;
    }

    let android_dir = root.join("native/android");
    let gradlew = android_dir.join("gradlew");
    let gradle_bin = if gradlew.exists() {
        Some(gradlew)
    } else if Command::new("gradle").arg("--version").output().is_ok() {
        Some(PathBuf::from("gradle"))
    } else {
        None
    };

    if let Some(gbin) = gradle_bin {
        run(Command::new(gbin)
            .current_dir(&android_dir)
            .arg("assembleRelease"))?;
        let aar_src = android_dir.join("build/outputs/aar/voxlet-android-release.aar");
        if aar_src.exists() {
            let aar_dst = root.join("packages/react-native/.cache/android/voxlet.aar");
            if let Some(p) = aar_dst.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            fs::copy(&aar_src, &aar_dst).map_err(|e| e.to_string())?;
            println!("Packaged standalone Android AAR -> {}", aar_dst.display());
            return Ok(());
        }
    }

    println!(
        "Staged Android JNI libraries under native/android/src/main/jniLibs/ (run Gradle assembleRelease in native/android to emit voxlet.aar)"
    );
    Ok(())
}

fn main() {
    let task = env::args().nth(1).unwrap_or_default();
    let res = match task.as_str() {
        "package-ios" => package_ios(),
        "package-android" => package_android(),
        "package-web" => package_web(),
        _ => Err("Usage: cargo xtask <package-ios | package-android | package-web>".into()),
    };
    if let Err(e) = res {
        eprintln!("xtask error: {e}");
        process::exit(1);
    }
}
