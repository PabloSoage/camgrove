//! The libraries of the system that FFmpeg needs when it is linked in (scripts/build-windows.ps1 and
//! build-desktop.sh), and the icon in Windows.

fn main() {
    let icon = "../../assets/logo/camgrove.ico";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    let linked_in = std::env::var_os("FFMPEG_DIR").is_some();
    let system = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if system == "macos" && linked_in {
        for framework in ["AudioToolbox", "CoreFoundation", "CoreMedia", "CoreServices", "CoreVideo", "VideoToolbox"] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
        // Rust links without the library of clang, and its own `__isPlatformVersionAtLeast` is lost with LTO.
        let clang =
            std::process::Command::new("cc").arg("--print-file-name=libclang_rt.osx.a").output().expect("cc is there");
        println!("cargo:rustc-link-arg={}", String::from_utf8_lossy(&clang.stdout).trim());
    }
    if system == "linux" && linked_in {
        for library in ["va", "va-drm", "drm", "m"] {
            println!("cargo:rustc-link-lib={library}");
        }
    }
    if system == "windows" {
        let mut resources = winresource::WindowsResource::new();
        resources.set_icon(icon);
        resources.compile().expect("the icon goes in the program");
        // A library left in the folder of the downloads is not loaded: only those of the system.
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
        for library in ["bcrypt", "ole32", "user32", "advapi32", "mfuuid", "strmiids"] {
            println!("cargo:rustc-link-lib={library}");
        }
    }
}
