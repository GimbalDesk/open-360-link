fn main() {
    let target = std::env::var("CARGO_CFG_TARGET_OS");
    if target.as_deref() == Ok("linux") {
        let source = "src/video_engine/v4l2_formats.c";
        println!("cargo:rerun-if-changed={source}");
        cc::Build::new().file(source).compile("link_v4l2_formats");
        return;
    }
    if target.as_deref() == Ok("windows") {
        if cfg!(windows) && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            build_windows_icon();
        }
        return;
    }
    if target.as_deref() != Ok("macos") {
        return;
    }
    let source = "src/video_engine/avfoundation.m";
    let microphone = "src/video_engine/microphone.m";
    let progress = "src/updates/progress.m";
    println!("cargo:rerun-if-changed={progress}");
    println!("cargo:rerun-if-changed=src/updates/progress.h");
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rerun-if-changed={microphone}");
    cc::Build::new()
        .file(source)
        .file(microphone)
        .file(progress)
        .flag("-fobjc-arc")
        .flag("-fblocks")
        .compile("link_avfoundation");
    for framework in [
        "AVFoundation",
        "AppKit",
        "Foundation",
        "IOKit",
        "CoreMedia",
        "CoreVideo",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

fn build_windows_icon() {
    use std::{env, path::PathBuf, process::Command};

    let assets = "../../assets";
    println!("cargo:rerun-if-changed={assets}/open-360-link.rc");
    println!("cargo:rerun-if-changed={assets}/orbit-lens.ico");
    let target = env::var("TARGET").expect("Cargo target");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"))
        .join("open-360-link.res");
    let status = cc::windows_registry::find_tool(&target, "rc.exe")
        .map(|tool| tool.to_command())
        .unwrap_or_else(|| Command::new("rc.exe"))
        .current_dir(assets)
        .args(["/nologo", "/fo"])
        .arg(&output)
        .arg("open-360-link.rc")
        .status()
        .expect("Windows SDK resource compiler (rc.exe)");
    assert!(status.success(), "Could not compile the Windows app icon");
    println!(
        "cargo:rustc-link-arg-bin=open-360-link-gui={}",
        output.display()
    );
}
