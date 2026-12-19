fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let flag = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            "/STACK:8388608"
        } else {
            "-Wl,--stack,8388608"
        };
        println!("cargo:rustc-link-arg-bin=opendj-tablet={flag}");
        embedded_controllers();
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

/// Include the shared MIDI manifest and the desktop-only HID endpoints.
/// Cargo watches every payload, including JavaScript and v2 device descriptors.
fn embedded_controllers() {
    use std::{collections::HashSet, fmt::Write, path::Path};
    println!("cargo:rerun-if-changed=controllers.txt");
    let mut names = HashSet::new();
    let mut table = String::from("const CONTROLLERS: &[(&str, &[u8])] = &[\n");
    println!("cargo:rerun-if-changed=desktop-controllers.txt");
    for name in include_str!("controllers.txt")
        .lines()
        .chain(include_str!("desktop-controllers.txt").lines())
        .map(str::trim)
    {
        if name.is_empty() || name.starts_with('#') {
            continue;
        }
        assert!(
            !name.contains([':', '\\'])
                && name.split('/').all(|p| !matches!(p, "" | "." | ".."))
                && names.insert(name.to_ascii_lowercase()),
            "invalid or duplicate Windows controller asset {name:?}"
        );
        let path = Path::new("../../res/controllers").join(name);
        assert!(
            path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0),
            "missing controller file {name:?}"
        );
        println!("cargo:rerun-if-changed={}", path.display());
        writeln!(
            table,
            r#"({name:?}, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../res/controllers/", {name:?}))),"#
        )
        .unwrap();
    }
    assert!(names.contains("common-controller-scripts.js"));
    table.push_str("];\n");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("windows_controllers.rs"), table).expect("bundle controller resources");
}
