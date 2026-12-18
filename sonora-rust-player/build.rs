fn main() {
    println!("cargo:rerun-if-changed=assets/sonora.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");

    if std::env::var("CARGO_CFG_TARGET_OS").ok().as_deref() == Some("windows") {
        let mut resource = winres::WindowsResource::new();
        resource
            .set_icon("assets/sonora.ico")
            .set_manifest_file("assets/app.manifest")
            .set("ProductName", "Sonora")
            .set("FileDescription", "Sonora Native Music Player")
            .set("CompanyName", "Sonora Project")
            .set("InternalName", "sonora")
            .set("OriginalFilename", "sonora.exe")
            .set("LegalCopyright", "Copyright © 2026 Sonora Project")
            .set("ProductVersion", env!("CARGO_PKG_VERSION"))
            .set("FileVersion", env!("CARGO_PKG_VERSION"));
        resource
            .compile()
            .expect("failed to embed Sonora icon and Windows version resources");
    }
}
