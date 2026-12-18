fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let flag = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            "/STACK:8388608"
        } else {
            "-Wl,--stack,8388608"
        };
        println!("cargo:rustc-link-arg-bin=opendj-tablet={flag}");
        #[cfg(windows)]
        windows_resources();
    }
    slint_build::compile_with_config(
        "ui/main.slint",
        slint_build::CompilerConfiguration::new().with_style("fluent-dark".into()),
    )
    .expect("compile the tablet UI");
}

#[cfg(windows)]
fn windows_resources() {
    // Generate the Explorer icon from the same artwork as the iPad build.
    let source = "ios/Assets.xcassets/AppIcon.appiconset/fr-az-1024.png";
    println!("cargo:rerun-if-changed={source}");
    let icon = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("fr-az.ico");
    image::open(source)
        .expect("open the app icon")
        .thumbnail(256, 256)
        .save(&icon)
        .expect("convert the app icon for Windows");
    winresource::WindowsResource::new()
        .set_icon(icon.to_str().expect("Windows icon path"))
        .set("ProductName", "FR-AZ")
        .set("FileDescription", "FR-AZ")
        .compile()
        .expect("embed Windows resources");
}
