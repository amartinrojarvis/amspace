use std::{env, path::PathBuf, process::Command};

fn main() {
    // Keep the AppKit and ScreenCaptureKit callbacks in ARC. Build one object
    // per Cargo target, including the Intel half of the universal app.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        other => panic!("unsupported macOS architecture: {other}"),
    };
    let source = "src/window_move/veil.m";
    println!("cargo:rerun-if-changed={source}");
    let object = out.join("veil.o");
    assert!(
        Command::new("xcrun")
            .args([
                "--sdk",
                "macosx",
                "clang",
                "-arch",
                arch,
                "-mmacosx-version-min=13.0",
                "-fobjc-arc",
                "-fblocks",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-Os",
                "-c",
                source,
                "-o"
            ])
            .arg(&object)
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-arg={}", object.display());
    // rustc links with -nodefaultlibs. Clang emits the availability check
    // helper for @available when targeting macOS 13.
    let resource = Command::new("xcrun")
        .args(["clang", "-print-resource-dir"])
        .output()
        .unwrap();
    assert!(resource.status.success());
    let path = String::from_utf8(resource.stdout).unwrap();
    println!(
        "cargo:rustc-link-arg={}/lib/darwin/libclang_rt.osx.a",
        path.trim()
    );
    println!("cargo:rustc-link-lib=framework=QuartzCore");
    println!("cargo:rustc-link-lib=framework=ScreenCaptureKit");
}
