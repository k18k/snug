//! For Android only: WebRTC in Java looks for its other half by name, and the linker would hide those names.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        webrtc_sys_build::configure_jni_symbols().expect("the names of WebRTC in Java are missing");
    }
}
