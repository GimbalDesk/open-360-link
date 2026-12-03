fn main() {
    let target = std::env::var("CARGO_CFG_TARGET_OS");
    if target.as_deref() == Ok("linux") {
        let source = "src/video_engine/v4l2_formats.c";
        println!("cargo:rerun-if-changed={source}");
        cc::Build::new().file(source).compile("link_v4l2_formats");
        return;
    }
    if target.as_deref() != Ok("macos") {
        return;
    }
    let source = "src/video_engine/avfoundation.m";
    println!("cargo:rerun-if-changed={source}");
    cc::Build::new()
        .file(source)
        .flag("-fobjc-arc")
        .flag("-fblocks")
        .compile("link_avfoundation");
    for framework in [
        "AVFoundation",
        "Foundation",
        "IOKit",
        "CoreMedia",
        "CoreVideo",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
