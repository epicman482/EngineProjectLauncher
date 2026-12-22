fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=assets/launcher.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/launcher.ico")
        .set("ProductName", "Engine Project Launcher")
        .set("FileDescription", "Engine Project Launcher")
        .set("OriginalFilename", "EngineProjectLauncher.exe")
        .set("ProductVersion", env!("CARGO_PKG_VERSION"))
        .set("FileVersion", env!("CARGO_PKG_VERSION"));
    res.compile().expect("Windows SDK resource compiler");
}
