//! Windows only: embed the icon (resource id 1, which GPUI windows load) and a version block into
//! `assay.exe`. Runs on the host, so the target OS comes from a Cargo variable.
//! Copied from duchuynguyen93/timbre build.rs (MIT).

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/assay.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/icon/assay.ico", "1");
        res.set("ProductName", "Assay");
        res.set(
            "FileDescription",
            "Assay - is this lossless file really lossless?",
        );
        res.set("LegalCopyright", "MIT License");
        if let Err(e) = res.compile() {
            println!("cargo:warning=cannot embed Windows resources: {e}");
        }
    }
}
