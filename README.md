# RustSerialMonitor

Windows 串口监控托盘工具，用 Rust 重写自 C++17 版本（原工程 `serial_monitor` V1.2.1）。

后台静默运行，无控制台、无主窗口；串口设备插入/移除时弹出 Windows 通知；托盘右键菜单显示当前串口列表。

## 功能

- 实时监控 COM 串口的插入和移除
- Windows 原生通知，显示 `COMx:设备描述`
- 系统托盘图标 + 右键菜单
  - 串口列表（动态刷新，无串口时显示禁用的「(无串口)」）
  - 版本（占位，禁用）
  - 退出
- 静默运行（`#![windows_subsystem = "windows"]`）
- 事件驱动（`WM_DEVICECHANGE`）+ 500ms 轮询兜底
- 单实例运行

## 相比原 C++ 版的修正

- 以纯 COM 口名作为比较键：设备描述变化不再误报成“拔插”
- COM 口自然排序（COM1, COM2, COM10…）
- UTF-16 固定缓冲区安全截断（不越界、不截断代理对）
- 扫描失败不会误报“全部串口被移除”
- 单个串口读取失败不影响整次扫描
- 多事件聚合成一条通知，避免互相覆盖
- 版本号统一（由 `Cargo.toml` 驱动版本资源，当前 1.0.0）
- 完整的托盘/菜单/设备通知清理

## 构建要求

- Windows 10 或更高版本
- Rust stable（MSVC target，本项目在 `x86_64-pc-windows-msvc` 验证）
- Visual Studio Build Tools（MSVC）+ Windows SDK（资源编译需要 `rc.exe`）

## 构建与运行

```powershell
cargo build --release
.\target\release\rustSerialMonitor.exe
```

本机 `CARGO_TARGET_DIR` 指向 `D:\rust\target`，产物实际在：

```
D:\rust\target\release\rustSerialMonitor.exe
```

`.cargo/config.toml` 已为 MSVC target 打开 `+crt-static`，单个 exe 即可分发。

## 测试

```powershell
cargo test                 # 纯逻辑单测（diff / 排序 / 截断 / 通知聚合）
cargo test -- --ignored    # 真机串口枚举冒烟测试
```

## 使用

1. 双击运行，托盘出现「串口监控」图标。
2. 插拔串口设备时会收到通知。
3. 右键托盘图标查看串口列表；「退出」关闭程序。

开机自启：把 exe 的快捷方式放进 `shell:startup` 目录即可。

## 目录结构

```
src/
  main.rs       入口、单实例、消息循环
  ports.rs      纯逻辑：Port / diff / COM 过滤 / 自然排序
  scanner.rs    Win32 串口枚举（SetupDi + SERIALCOMM 兜底）
  tray.rs       托盘、菜单、窗口消息
  notify.rs     事件 → 通知文案
  winutil.rs    UTF-16 转换、安全截断、调试日志
resources/
  serial_monitor.ico
  app.manifest
```

## 许可证

MIT License，见 `LICENSE`。
