//! Cross-platform packaging automation for pure-npm zero-download distribution:
//! - `cargo xtask package-web [--with-compiler | --compiler-only] [--out-dir <dir>]` -> One wasm-bindgen module per mode.
//! - `cargo xtask package-ios [--render-only]` -> Device and simulator VoxletKit.xcframework.
//! - `cargo xtask package-android [--render-only] [--skip-aar]` -> arm64-v8a and x86_64 JNI + Kotlin bridge.
//! - `cargo xtask package-cli [--target T]`   -> Builds release `voxlet` CLI into `packages/cli-platforms/<os>-<cpu>/bin`
//! - `cargo xtask sync-licenses`              -> Copies root `LICENSE` into all publishable npm packages
//! - `cargo xtask package-engine`             -> Stages the embeddable SDKs without CLI/MCP binaries
//! - `cargo xtask package-npm`                -> Orchestrates all host-buildable npm artifacts + license sync
//!
//! Combined native SDKs go to `packages/native/<platform>/prebuilt`.
//! Playback-only builds go to `target/native-<platform>-player`.

use std::env;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

const PUBLISHABLE_PACKAGE_DIRS: &[&str] = &[
    "packages/protocol",
    "packages/web",
    "packages/react-native",
    "packages/native/ios",
    "packages/native/android",
    "packages/cli",
    "packages/cli-platforms/darwin-arm64",
    "packages/cli-platforms/darwin-x64",
    "packages/cli-platforms/linux-arm64",
    "packages/cli-platforms/linux-x64",
    "packages/cli-platforms/win32-x64",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

const DIST_PROFILE: &str = "dist";
const MOBILE_PROFILE: &str = "mobile";

fn engine_build(subcommand: &str, profile: &str) -> Command {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(repo_root())
        .args([subcommand, "--profile", profile, "-p", "voxlet-ffi"]);
    cmd
}

fn mobile_build(target: &str, with_compiler: bool) -> Command {
    let android = target.ends_with("-android");
    let mut cmd = engine_build(if android { "rustc" } else { "build" }, MOBILE_PROFILE);
    cmd.args(["--target", target]);
    if with_compiler {
        cmd.args(["--features", "native-compiler"]);
    }
    let mut flags = Vec::new();
    // Rust panic locations otherwise repeat the build user's absolute registry path.
    if let Some(home) = env::var_os("CARGO_HOME") {
        let registry = Path::new(&home).join("registry/src");
        flags.push(format!("--remap-path-prefix={}=deps", registry.display()));
    }
    if android {
        // Keep frame pointers for profilers without emitting an unwind record
        // for every outlined Rust helper in this panic-abort profile.
        flags.push("-Cforce-unwind-tables=no".into());
        flags.push("-Cforce-frame-pointers=yes".into());
    }
    if !flags.is_empty() {
        cmd.arg("--config")
            .arg(format!("target.{target}.rustflags={flags:?}"));
    }
    cmd
}

fn report_binary(path: &Path, target: &str, mode: &str) -> Result<(), String> {
    let bytes = fs::metadata(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .len();
    println!("{target} ({mode}): {bytes} bytes -> {}", path.display());
    Ok(())
}

fn run(cmd: &mut Command) -> Result<(), String> {
    println!("+ {:?}", cmd);
    let status = cmd.status().map_err(|e| format!("failed to spawn: {e}"))?;
    if !status.success() {
        return Err(format!("command exited with {status}"));
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    if !src.exists() {
        return Err(format!("source directory does not exist: {}", src.display()));
    }
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            fs::copy(&from, &to).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn target_installed(target: &str) -> bool {
    Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .any(|line| line.trim() == target)
        })
        .unwrap_or(false)
}

fn host_rust_target() -> String {
    let os = match env::consts::OS {
        "macos" => "apple-darwin",
        "linux" => "unknown-linux-gnu",
        "windows" => "pc-windows-msvc",
        other => other,
    };
    format!("{}-{os}", env::consts::ARCH)
}

fn sync_licenses() -> Result<(), String> {
    let root = repo_root();
    let files = ["LICENSE"];
    for file in files {
        let src = root.join(file);
        if !src.exists() {
            return Err(format!("missing root license file: {}", src.display()));
        }
        for pkg in PUBLISHABLE_PACKAGE_DIRS {
            let pkg_dir = root.join(pkg);
            if pkg_dir.is_dir() {
                fs::copy(&src, pkg_dir.join(file)).map_err(|e| {
                    format!("failed to copy {file} to {}: {e}", pkg_dir.display())
                })?;
            }
        }
    }
    println!(
        "Synced LICENSE into {} publishable npm packages",
        PUBLISHABLE_PACKAGE_DIRS.len()
    );
    Ok(())
}

/// Packages `VoxletKit.xcframework` (`ios-arm64` + `ios-arm64-simulator`) as a dynamic framework
/// into `@voxlet/native-ios/prebuilt` and mirrors it into `@voxlet/react-native/.cache/ios`.
fn package_ios(with_compiler: bool) -> Result<(), String> {
    if env::consts::OS != "macos" {
        return Err("package-ios requires macOS with Xcode SDKs".into());
    }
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
    // The dynamic framework exports Swift, Objective-C and the entire C ABI.
    // Rust's private v0 and legacy mangled names must not root otherwise dead code.
    let private_symbols = stage.join("rust-private.txt");
    fs::write(&private_symbols, "__R*\n__ZN*\n").map_err(|e| e.to_string())?;
    let mut framework_paths = Vec::new();

    for (rust_target, sdk, swift_target, module_triple, dir_tag) in slices {
        run(&mut mobile_build(rust_target, with_compiler))?;

        let static_lib = root
            .join("target")
            .join(rust_target)
            .join(MOBILE_PROFILE)
            .join("libvoxlet_ffi.a");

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
            "-Osize",
            swift_src.to_str().unwrap(),
            "-Xlinker",
            "-install_name",
            "-Xlinker",
            "@rpath/VoxletKit.framework/VoxletKit",
            "-Xlinker",
            "-force_load",
            "-Xlinker",
            static_lib.to_str().unwrap(),
            "-Xlinker",
            "-unexported_symbols_list",
            "-Xlinker",
            private_symbols.to_str().unwrap(),
            "-Xlinker",
            "-dead_strip",
            // Omit the Rust archive's debug map (including local object paths)
            // before the linker signs the simulator slice.
            "-Xlinker",
            "-S",
            "-Xlinker",
            "-x",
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
        // Swift emits source locations and an ABI comparison report beside the
        // importable module. Neither belongs in the distributed framework.
        for suffix in ["swiftsourceinfo", "abi.json"] {
            let sidecar = mod_dir.join(format!("{module_triple}.{suffix}"));
            if sidecar.exists() {
                fs::remove_file(&sidecar).map_err(|e| format!("{}: {e}", sidecar.display()))?;
            }
        }
        report_binary(&bin_out, rust_target, native_mode(with_compiler))?;

        let version = env!("CARGO_PKG_VERSION");
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>VoxletKit</string>
  <key>CFBundleIdentifier</key><string>dev.voxlet.VoxletKit</string>
  <key>CFBundleName</key><string>VoxletKit</string>
  <key>CFBundlePackageType</key><string>FMWK</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>MinimumOSVersion</key><string>17.0</string>
</dict>
</plist>
"#
        );
        fs::write(fw_dir.join("Info.plist"), plist).map_err(|e| e.to_string())?;
        framework_paths.push(fw_dir);
    }

    let npm_xcf = native_prebuilt(&root, "ios", with_compiler).join("VoxletKit.xcframework");
    if npm_xcf.exists() {
        fs::remove_dir_all(&npm_xcf).map_err(|e| e.to_string())?;
    }
    if let Some(p) = npm_xcf.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }

    let mut xcf_cmd = Command::new("xcodebuild");
    xcf_cmd.arg("-create-xcframework");
    for fw in &framework_paths {
        xcf_cmd.arg("-framework").arg(fw);
    }
    xcf_cmd.arg("-output").arg(&npm_xcf);
    run(&mut xcf_cmd)?;

    // Mirror into @voxlet/react-native/.cache/ios for immediate local monorepo usage.
    let rn_xcf = root.join("packages/react-native/.cache/ios/VoxletKit.xcframework");
    if rn_xcf.exists() {
        fs::remove_dir_all(&rn_xcf).map_err(|e| e.to_string())?;
    }
    copy_dir_recursive(&npm_xcf, &rn_xcf)?;

    println!("Packaged iOS xcframework -> {}", npm_xcf.display());
    println!("Mirrored iOS xcframework -> {}", rn_xcf.display());
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WebPackage {
    Player,
    Compiler,
    Full,
}

fn package_web(package: WebPackage, out_dir_arg: Option<String>) -> Result<(), String> {
    let root = repo_root();
    let mut cmd = engine_build("build", DIST_PROFILE);
    cmd.args(["--target", "wasm32-unknown-unknown"]);
    if package == WebPackage::Compiler {
        cmd.arg("--no-default-features");
    }
    if package != WebPackage::Player {
        cmd.args(["--features", "web-compiler"]);
    }
    run(&mut cmd)?;

    let wasm_in = root
        .join("target/wasm32-unknown-unknown")
        .join(DIST_PROFILE)
        .join("voxlet_ffi.wasm");
    let (mode, default_dir) = match package {
        WebPackage::Player => ("render-only", "packages/web/wasm"),
        WebPackage::Compiler => ("compiler-only", "target/wasm-compiler-only"),
        WebPackage::Full => ("player + compiler", "target/wasm-compiler"),
    };
    let out_dir = root.join(out_dir_arg.as_deref().unwrap_or(default_dir));
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;

    if Command::new("wasm-bindgen")
        .arg("--version")
        .output()
        .is_ok()
    {
        run(Command::new("wasm-bindgen").args([
            "--target",
            "web",
            "--remove-name-section",
            "--out-dir",
            out_dir.to_str().unwrap(),
            wasm_in.to_str().unwrap(),
        ]))?;
        // Remove stale unoptimized raw binary so npm tarballs only ship the wasm-bindgen output.
        let stale_raw = out_dir.join("voxlet_ffi.wasm");
        if stale_raw.exists() {
            fs::remove_file(&stale_raw).map_err(|e| e.to_string())?;
        }
        report_binary(&out_dir.join("voxlet_ffi_bg.wasm"), "web", mode)?;
    } else {
        fs::copy(&wasm_in, out_dir.join("voxlet_ffi.wasm")).map_err(|e| e.to_string())?;
        println!(
            "Compiled raw WASM binary ({mode}) -> {} (install `wasm-bindgen-cli` to regenerate JS glue)",
            out_dir.join("voxlet_ffi.wasm").display()
        );
    }
    Ok(())
}

// Keep each variant isolated so a local playback build cannot silently
// replace the compiler-enabled binary in a subsequent npm release.
fn native_prebuilt(root: &Path, platform: &str, with_compiler: bool) -> PathBuf {
    if with_compiler {
        root.join("packages/native").join(platform).join("prebuilt")
    } else {
        root.join(format!("target/native-{platform}-player"))
    }
}

fn native_mode(with_compiler: bool) -> &'static str {
    if with_compiler {
        "with native-compiler"
    } else {
        "render-only"
    }
}

fn discover_android_ndk_bin() -> Option<PathBuf> {
    let mut ndk_roots: Vec<PathBuf> = Vec::new();
    for var in ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "NDK_HOME"] {
        if let Ok(val) = env::var(var) {
            if !val.is_empty() {
                ndk_roots.push(PathBuf::from(val));
            }
        }
    }

    let mut sdk_roots: Vec<PathBuf> = Vec::new();
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(val) = env::var(var) {
            if !val.is_empty() {
                sdk_roots.push(PathBuf::from(val));
            }
        }
    }
    if let Ok(home) = env::var("HOME") {
        sdk_roots.push(PathBuf::from(home).join("Library/Android/sdk"));
    }

    for sdk in sdk_roots {
        let ndk_parent = sdk.join("ndk");
        if let Ok(entries) = fs::read_dir(&ndk_parent) {
            let mut versions: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|entry| entry.path()))
                .filter(|p| p.is_dir())
                .collect();
            versions.sort();
            versions.reverse();
            ndk_roots.extend(versions);
        }
    }

    let prebuilt_hosts = ["darwin-arm64", "darwin-x86_64", "linux-x86_64", "windows-x86_64"];
    for ndk in ndk_roots {
        let prebuilt = ndk.join("toolchains/llvm/prebuilt");
        for host in prebuilt_hosts {
            let bin = prebuilt.join(host).join("bin");
            if bin.join("llvm-ar").exists() || bin.join("llvm-ar.exe").exists() {
                return Some(bin);
            }
        }
    }
    None
}

// Keep the NDK clang driver, CRT and sysroot. Its bundled linker can predate
// compression-aware section ordering, so also check the host Rust toolchain.
fn android_size_linker(ndk_bin: &Path) -> Option<PathBuf> {
    let name = format!("ld.lld{}", env::consts::EXE_SUFFIX);
    let supports_sort = |path: &Path| {
        Command::new(path).arg("--help").output().is_ok_and(|out| {
            out.status.success()
                && String::from_utf8_lossy(&out.stdout).contains("--bp-compression-sort-section=")
        })
    };
    let ndk = ndk_bin.join(&name);
    if supports_sort(&ndk) {
        return Some(ndk);
    }
    let output = Command::new("rustc")
        .args(["--print", "target-libdir"])
        .output()
        .ok()?;
    let lib = String::from_utf8(output.stdout).ok()?;
    let rust = Path::new(lib.trim())
        .parent()?
        .join("bin/gcc-ld")
        .join(name);
    supports_sort(&rust).then_some(rust)
}

fn package_android(with_compiler: bool, skip_aar: bool) -> Result<(), String> {
    let root = repo_root();
    let ndk_bin = discover_android_ndk_bin()
        .ok_or("Android NDK not found (set ANDROID_NDK_HOME or install NDK under ANDROID_HOME/ndk)")?;
    println!("Using Android NDK toolchain: {}", ndk_bin.display());

    let api_level = env::var("VOXLET_ANDROID_API").unwrap_or_else(|_| "26".into());
    let exe_suffix = if cfg!(windows) { ".exe" } else { "" };
    let cmd_suffix = if cfg!(windows) { ".cmd" } else { "" };
    let ar_bin = ndk_bin.join(format!("llvm-ar{exe_suffix}"));
    let strip_bin = ndk_bin.join(format!("llvm-strip{exe_suffix}"));
    let size_linker = android_size_linker(&ndk_bin);

    let targets = [
        (
            "aarch64-linux-android",
            "arm64-v8a",
            "aarch64-linux-android",
            "AARCH64_LINUX_ANDROID",
        ),
        (
            "x86_64-linux-android",
            "x86_64",
            "x86_64-linux-android",
            "X86_64_LINUX_ANDROID",
        ),
    ];

    let npm_prebuilt = native_prebuilt(&root, "android", with_compiler);
    if npm_prebuilt.exists() {
        fs::remove_dir_all(&npm_prebuilt).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&npm_prebuilt).map_err(|e| e.to_string())?;

    for (rust_target, abi_dir, clang_prefix, env_upper) in targets {
        let clang = ndk_bin.join(format!("{clang_prefix}{api_level}-clang{cmd_suffix}"));
        let clangxx = ndk_bin.join(format!("{clang_prefix}{api_level}-clang++{cmd_suffix}"));
        if !clang.exists() {
            return Err(format!("missing NDK clang compiler: {}", clang.display()));
        }

        let env_lower = rust_target.replace('-', "_");
        let mut cargo_cmd = mobile_build(rust_target, with_compiler);
        cargo_cmd
            .env(format!("CARGO_TARGET_{env_upper}_LINKER"), &clang)
            .env(format!("CC_{env_lower}"), &clang)
            .env(format!("CXX_{env_lower}"), &clangxx)
            .env(format!("AR_{env_lower}"), &ar_bin);
        // Only the final shared library needs the linker arguments. Leave the
        // minimum API configurable and retain support for 16 KiB page devices.
        cargo_cmd.args([
            "--",
            "-Clink-arg=-Wl,--icf=safe,-z,max-page-size=16384,-z,common-page-size=16384",
        ]);
        if api_level.parse::<u32>().is_ok_and(|api| api >= 23) {
            cargo_cmd.arg("-Clink-arg=-Wl,--pack-dyn-relocs=android");
        }
        if let Some(linker) = &size_linker {
            cargo_cmd
                .arg(format!("-Clink-arg=--ld-path={}", linker.display()))
                .args([
                    "-Clink-arg=-Wl,--bp-compression-sort-section=.text*",
                    "-Clink-arg=-Wl,--bp-compression-sort-section=.rodata*",
                ]);
        }
        run(&mut cargo_cmd)?;

        let so_src = root
            .join("target")
            .join(rust_target)
            .join(MOBILE_PROFILE)
            .join("libvoxlet_ffi.so");

        // Stage into monorepo native/android jniLibs for Gradle AAR builds & local dev.
        let native_dst_dir = root.join("native/android/src/main/jniLibs").join(abi_dir);
        fs::create_dir_all(&native_dst_dir).map_err(|e| e.to_string())?;
        let stripped = native_dst_dir.join("libvoxlet_ffi.so");
        run(Command::new(&strip_bin)
            .args(["--strip-unneeded", "-o"])
            .arg(&stripped)
            .arg(&so_src))?;
        report_binary(&stripped, abi_dir, native_mode(with_compiler))?;

        // Stage directly into @voxlet/native-android/prebuilt/jniLibs.
        let npm_dst_dir = npm_prebuilt.join("jniLibs").join(abi_dir);
        fs::create_dir_all(&npm_dst_dir).map_err(|e| e.to_string())?;
        fs::copy(&stripped, npm_dst_dir.join("libvoxlet_ffi.so")).map_err(|e| e.to_string())?;
    }

    // Copy Kotlin wrapper + ProGuard consumer rules so @voxlet/native-android works standalone even without prebuilt AAR.
    let java_src = root.join("native/android/src/main/java/com/voxlet/VoxletView.kt");
    let java_dst = npm_prebuilt.join("java/com/voxlet/VoxletView.kt");
    if let Some(p) = java_dst.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    fs::copy(&java_src, &java_dst).map_err(|e| e.to_string())?;

    let rules_src = root.join("native/android/consumer-rules.pro");
    if rules_src.exists() {
        fs::copy(&rules_src, npm_prebuilt.join("consumer-rules.pro"))
            .map_err(|e| e.to_string())?;
    }

    let android_dir = root.join("native/android");
    let gradlew = android_dir.join("gradlew");
    let gradle_bin = if skip_aar {
        None
    } else if gradlew.exists() {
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
            fs::copy(&aar_src, npm_prebuilt.join("voxlet.aar")).map_err(|e| e.to_string())?;
            let aar_cache = root.join("packages/react-native/.cache/android/voxlet.aar");
            if let Some(p) = aar_cache.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            fs::copy(&aar_src, &aar_cache).map_err(|e| e.to_string())?;
            println!(
                "Packaged Android AAR + JNI libs -> {}",
                npm_prebuilt.display()
            );
            return Ok(());
        }
    }

    println!(
        "Staged Android JNI libs (arm64-v8a + x86_64) + Kotlin bridge -> {}",
        npm_prebuilt.display()
    );
    Ok(())
}

fn package_cli(target_arg: Option<String>) -> Result<(), String> {
    let root = repo_root();
    let target = target_arg.unwrap_or_else(host_rust_target);
    let (pkg_dir_name, bin_name) = match target.as_str() {
        "aarch64-apple-darwin" => ("darwin-arm64", "voxlet"),
        "x86_64-apple-darwin" => ("darwin-x64", "voxlet"),
        "aarch64-unknown-linux-gnu" => ("linux-arm64", "voxlet"),
        "x86_64-unknown-linux-gnu" => ("linux-x64", "voxlet"),
        "x86_64-pc-windows-msvc" => ("win32-x64", "voxlet.exe"),
        other => {
            return Err(format!(
                "unsupported CLI target '{other}'. Expected one of: aarch64-apple-darwin, x86_64-apple-darwin, aarch64-unknown-linux-gnu, x86_64-unknown-linux-gnu, x86_64-pc-windows-msvc"
            ))
        }
    };

    let mut cmd = Command::new("cargo");
    cmd.current_dir(&root)
        .args(["build", "--release", "-p", "voxlet-cli"]);
    let is_host = target == host_rust_target();
    if !is_host {
        cmd.args(["--target", &target]);
    }
    run(&mut cmd)?;

    let built_bin = if is_host {
        root.join("target/release").join(bin_name)
    } else {
        root.join("target").join(&target).join("release").join(bin_name)
    };
    if !built_bin.exists() {
        return Err(format!("expected built CLI binary missing: {}", built_bin.display()));
    }

    let out_dir = root
        .join("packages/cli-platforms")
        .join(pkg_dir_name)
        .join("bin");
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let dst = out_dir.join(bin_name);
    fs::copy(&built_bin, &dst).map_err(|e| e.to_string())?;

    #[cfg(unix)]
    if bin_name == "voxlet" {
        let mut perms = fs::metadata(&dst).map_err(|e| e.to_string())?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&dst, perms).map_err(|e| e.to_string())?;
    }

    println!("Packaged CLI binary ({target}) -> {}", dst.display());
    Ok(())
}

fn package_npm(include_cli: bool) -> Result<(), String> {
    let mut built = Vec::new();
    let mut skipped = Vec::new();

    sync_licenses()?;
    built.push("licenses");

    if target_installed("wasm32-unknown-unknown") {
        package_web(WebPackage::Player, None)?;
        package_web(WebPackage::Compiler, None)?;
        package_web(WebPackage::Full, None)?;
        built.push("web (player, compiler, combined)");
    } else {
        skipped.push("web (missing wasm32-unknown-unknown target)");
    }

    if include_cli {
        package_cli(None)?;
        built.push("cli (host)");
    }

    if env::consts::OS == "macos"
        && target_installed("aarch64-apple-ios")
        && target_installed("aarch64-apple-ios-sim")
    {
        package_ios(false)?;
        package_ios(true)?;
        built.push("native-ios (player, combined)");
    } else {
        skipped.push("native-ios (requires macOS + ios rustup targets)");
    }

    if discover_android_ndk_bin().is_some()
        && target_installed("aarch64-linux-android")
        && target_installed("x86_64-linux-android")
    {
        package_android(false, true)?;
        package_android(true, false)?;
        built.push("native-android (player, combined)");
    } else {
        skipped.push("native-android (requires Android NDK + android rustup targets)");
    }

    let task = if include_cli {
        "package-npm"
    } else {
        "package-engine"
    };
    println!("\n=== {task} summary ===");
    println!("Built:   {}", built.join(", "));
    if !skipped.is_empty() {
        println!("Skipped: {}", skipped.join(", "));
    }
    Ok(())
}

fn main() {
    let mut args = env::args().skip(1);
    let task = args.next().unwrap_or_default();
    let res = match task.as_str() {
        "package-ios" => {
            let render_only = args.any(|f| f == "--render-only");
            package_ios(!render_only)
        }
        "package-android" => {
            let mut render_only = false;
            let mut skip_aar = false;
            let mut unknown = None;
            for flag in args {
                match flag.as_str() {
                    "--render-only" => render_only = true,
                    "--skip-aar" => skip_aar = true,
                    _ => {
                        unknown = Some(flag);
                        break;
                    }
                }
            }
            match unknown {
                Some(flag) => Err(format!(
                    "unknown package-android flag '{flag}' (expected --render-only or --skip-aar)"
                )),
                None => package_android(!render_only, skip_aar),
            }
        }
        "package-web" => {
            let mut package = WebPackage::Player;
            let mut out_dir = None;
            let mut unknown = None;
            while let Some(flag) = args.next() {
                if matches!(flag.as_str(), "--with-compiler" | "--compiler-only") {
                    if package != WebPackage::Player {
                        unknown = Some(flag);
                        break;
                    }
                    package = if flag == "--compiler-only" {
                        WebPackage::Compiler
                    } else {
                        WebPackage::Full
                    };
                } else if flag == "--out-dir" {
                    match args.next() {
                        Some(dir) => out_dir = Some(dir),
                        None => {
                            unknown = Some("--out-dir (missing path)".into());
                            break;
                        }
                    }
                } else if let Some(dir) = flag.strip_prefix("--out-dir=") {
                    out_dir = Some(dir.to_string());
                } else {
                    unknown = Some(flag);
                    break;
                }
            }
            match unknown {
                Some(flag) => Err(format!(
                    "invalid package-web flag '{flag}' (choose at most one of --with-compiler and --compiler-only, plus optional --out-dir <dir>)"
                )),
                None => package_web(package, out_dir),
            }
        }
        "package-cli" => {
            let mut target = None;
            while let Some(flag) = args.next() {
                if flag == "--target" {
                    target = args.next();
                } else {
                    target = Some(flag);
                }
            }
            package_cli(target)
        }
        "sync-licenses" => sync_licenses(),
        "package-engine" => package_npm(false),
        "package-npm" => package_npm(true),
        _ => Err(
            "Usage: cargo xtask <package-ios | package-android | package-web [--with-compiler | --compiler-only] [--out-dir <dir>] | package-cli [--target T] | sync-licenses | package-engine | package-npm>"
                .into(),
        ),
    };
    if let Err(e) = res {
        eprintln!("xtask error: {e}");
        process::exit(1);
    }
}
