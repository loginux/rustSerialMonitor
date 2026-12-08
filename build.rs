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
    res.set("FileDescription", "串口监控 (RustSerialMonitor)");
    res.set("ProductName", "RustSerialMonitor");
    res.set("FileVersion", "1.2.1.0");
    res.set("ProductVersion", "1.2.1.0");
    res.set("OriginalFilename", "rustSerialMonitor.exe");
    res.set("LegalCopyright", "MIT License");

    if let Err(err) = res.compile() {
        eprintln!("winresource 编译资源失败: {err}");
        std::process::exit(1);
    }
}
