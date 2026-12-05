fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_edition((1, 19));
    slint_build::compile_with_config("ui/main.slint", config).expect("Slint compilation failed");

    // Executable icon (Explorer, pinned taskbar). The window icon itself is
    // defined in ui/main.slint. Requires `rc.exe` (Windows SDK, already
    // included with Visual Studio Build Tools).
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("FileDescription", "LightNotes");
        res.set("ProductName", "LightNotes");
        res.compile().expect("failed to add Windows icon");
    }

    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.png");
}
