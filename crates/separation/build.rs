fn main() {
    println!("cargo:rerun-if-changed=src/mel");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios") {
        cc::Build::new()
            .cpp(true)
            .std("c++17")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .flag("-O3")
            .file("src/mel/vocals.mm")
            .compile("fr_vocals");
        for lib in ["Foundation", "Metal", "MetalPerformanceShaders"] {
            println!("cargo:rustc-link-lib=framework={lib}");
        }
    }
}
