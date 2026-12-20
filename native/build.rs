fn main() {
    #[cfg(windows)]
    {
        let v = env!("CARGO_PKG_VERSION");
        println!("cargo:rerun-if-changed=package/game.ico");
        let mut rc = winresource::WindowsResource::new();
        rc.set_icon("package/game.ico")
            .set("FileDescription", "W22NDC Stand-alone")
            .set("OriginalFilename", "W22NDC Stand-alone.exe")
            .set("InternalName", "w22ndc")
            .set("ProductName", "W22NDC Stand-alone")
            .set("FileVersion", v)
            .set("ProductVersion", v)
            .compile()
            .expect("Windows SDK resource compiler");
    }
}
