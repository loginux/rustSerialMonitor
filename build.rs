fn main() {
    println!("cargo:rerun-if-changed=resources/serial_monitor.ico");
    println!("cargo:rerun-if-changed=resources/app.manifest");

    // 只在 Windows 目标上嵌入资源。
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }

    let mut res = winresource::WindowsResource::new();
    res.set_icon("resources/serial_monitor.ico");
    res.set_manifest_file("resources/app.manifest");
    // 版本号统一来自 Cargo.toml，避免多处漂移。
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let version4 = format!("{version}.0");
    res.set("FileDescription", "串口监控 (RustSerialMonitor)");
    res.set("ProductName", "RustSerialMonitor");
    res.set("FileVersion", &version4);
    res.set("ProductVersion", &version4);
    res.set("OriginalFilename", "rustSerialMonitor.exe");
    res.set("LegalCopyright", "MIT License");

    if let Err(err) = res.compile() {
        eprintln!("winresource 编译资源失败: {err}");
        std::process::exit(1);
    }
}
