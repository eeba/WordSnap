fn main() {
    tauri_build::build();

    let mut build = cc::Build::new();
    build
        .file("objc/vision.mm")
        .flag("-fobjc-arc")
        .flag("-mmacosx-version-min=11.0")
        .flag("-Wno-deprecated-declarations");
    build.compile("libvs_shim.a");
    for f in ["Foundation", "AppKit", "Vision", "CoreGraphics", "ApplicationServices", "Security"] {
        println!("cargo:rustc-link-lib=framework={f}");
    }
    // .mm 含 C++ EH  personality（__gxx_personality_v0），须链 libc++
    println!("cargo:rustc-link-lib=c++");
    println!("cargo:rerun-if-changed=objc/vision.mm");
}
