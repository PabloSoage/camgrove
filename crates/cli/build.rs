//! The icon, in Windows.

fn main() {
    let icon = "../../assets/logo/camgrove.ico";
    println!("cargo:rerun-if-changed={icon}");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "windows") {
        let mut resources = winresource::WindowsResource::new();
        resources.set_icon(icon);
        resources.compile().expect("the icon goes in the program");
    }
}
