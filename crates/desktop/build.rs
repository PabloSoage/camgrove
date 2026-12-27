//! In Windows: the icon, and the libraries of the system that FFmpeg needs when it is linked in.

fn main() {
    let icon = "../../assets/logo/camgrove.ico";
    println!("cargo:rerun-if-changed={icon}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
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
