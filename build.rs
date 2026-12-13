fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/icon.ico");
        println!("cargo:rerun-if-changed=assets/veltro.rc");
        println!("cargo:rerun-if-changed=assets/veltro.manifest.xml");
        embed_resource::compile("assets/veltro.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
