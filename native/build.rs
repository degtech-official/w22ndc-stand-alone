// A form can be painted before the video thread has produced its first
// texture. Use the actual opening packet so there is no placeholder frame.
fn cover(name: &str) {
    use std::{
        fs,
        io::{BufRead, BufReader, Read},
        path::PathBuf,
    };
    let src = format!("../assets/menu/{name}.mjpeg");
    println!("cargo:rerun-if-changed={src}");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let mut input = BufReader::new(fs::File::open(src).unwrap()).take(5 * 1024 * 1024);
    let mut jpeg = vec![];
    while !jpeg.ends_with(&[0xff, 0xd9]) {
        assert!(
            input.read_until(0xd9, &mut jpeg).unwrap() > 0,
            "Incomplete opening frame of {name}"
        );
    }
    assert!(jpeg.starts_with(&[0xff, 0xd8]));
    fs::write(out.join(format!("{name}.jpg")), jpeg).unwrap();
}

fn main() {
    for key in [
        "hero-compact",
        "orbit-compact",
        "result-compact",
        "night-compact",
        "night-compact-05",
    ] {
        cover(key);
    }
    #[cfg(windows)]
    {
        let v = env!("CARGO_PKG_VERSION");
        let (base, revision) = v.split_once('+').expect("client revision");
        let numeric = base.split('.').chain([revision]).fold(0u64, |code, n| {
            (code << 16) | u64::from(n.parse::<u16>().expect("Windows version component"))
        });
        println!("cargo:rerun-if-changed=package/game.ico");
        let mut rc = winresource::WindowsResource::new();
        rc.set_icon("package/game.ico")
            .set("FileDescription", "W22NDC Stand-alone")
            .set("OriginalFilename", "W22NDC Stand-alone.exe")
            .set("InternalName", "w22ndc")
            .set("ProductName", "W22NDC Stand-alone")
            .set("FileVersion", v)
            .set("ProductVersion", v)
            .set_version_info(winresource::VersionInfo::FILEVERSION, numeric)
            .set_version_info(winresource::VersionInfo::PRODUCTVERSION, numeric)
            .compile()
            .expect("Windows SDK resource compiler");
    }
}
