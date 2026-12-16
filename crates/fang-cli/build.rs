//! Embeds the Fang Windows application icon and PE version metadata into `fang.exe`.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/fang.ico");
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/fang.ico")
            .set("ProductName", "Fang")
            .set(
                "FileDescription",
                "Fang Universal Pure-Rust Peripheral Control",
            )
            .set("LegalCopyright", "Fang Contributors (MIT / Apache-2.0)");
        if let Err(err) = res.compile() {
            println!("cargo:warning=failed to embed Windows icon resource: {err}");
        }
    }
}
