//! RustSerialMonitor：Windows 串口监控托盘工具。
//!
//! - 系统托盘常驻，无控制台、无主窗口；
//! - 串口插入/移除时弹 Windows 通知；
//! - 事件驱动（WM_DEVICECHANGE）+ 500ms 轮询兜底。

#![windows_subsystem = "windows"]
// 产品名统一为 rustSerialMonitor（CamelCase），不按 Rust crate 的 snake_case 习惯改名。
#![allow(non_snake_case)]

mod notify;
mod ports;
mod scanner;
mod tray;
mod winutil;

use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_SUCCESS, GetLastError, HINSTANCE, SetLastError,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW, LoadIconW,
    MB_ICONERROR, MB_OK, MSG, MessageBoxW, RegisterClassW, SetTimer, SetWindowLongPtrW,
    TranslateMessage, UnregisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW,
};
use windows::core::{Error, PCWSTR, w};

use crate::tray::App;
use crate::winutil::debug_log;

const TIMER_POLL: usize = 1;
const POLL_INTERVAL_MS: u32 = 500;

fn main() {
    if let Err(err) = unsafe { run() } {
        // 没有控制台，启动失败必须用对话框告诉用户。
        let text = winutil::to_wide_nul(&format!("程序启动失败:\n{err}"));
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(text.as_ptr()),
                w!("串口监控"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

unsafe fn run() -> windows::core::Result<()> {
    // 单实例：命名互斥量已存在则静默退出。
    unsafe { SetLastError(ERROR_SUCCESS) };
    let _mutex =
        unsafe { CreateMutexW(None, false, w!("Local\\RustSerialMonitor_SingleInstance")) }?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return Ok(());
    }

    if let Err(err) = unsafe { SetCurrentProcessExplicitAppUserModelID(w!("RustSerialMonitor")) } {
        debug_log(&format!("设置 AppUserModelID 失败: {err}"));
    }

    let hinstance = unsafe { GetModuleHandleW(None) }?;
    let hicon = unsafe {
        LoadIconW(
            Some(HINSTANCE(hinstance.0)),
            PCWSTR(std::ptr::without_provenance(1)),
        )
    }?;

    let wc = WNDCLASSW {
        lpfnWndProc: Some(tray::wndproc),
        hInstance: HINSTANCE(hinstance.0),
        hIcon: hicon,
        lpszClassName: w!("RustSerialMonitorWindow"),
        ..Default::default()
    };
    if unsafe { RegisterClassW(&wc) } == 0 {
        return Err(Error::from_thread());
    }

    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("RustSerialMonitorWindow"),
            w!("RustSerialMonitor"),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(HINSTANCE(hinstance.0)),
            None,
        )
    }?;

    let mut app = Box::new(unsafe { App::new(hwnd, hicon) });
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut *app as *mut App as isize) };

    app.show_notification("串口监控", "串口监控已启动，正在监控串口变化...");
    if unsafe { SetTimer(Some(hwnd), TIMER_POLL, POLL_INTERVAL_MS, None) } == 0 {
        debug_log("SetTimer 失败：只能依赖 WM_DEVICECHANGE 触发扫描");
    }

    let mut msg = MSG::default();
    loop {
        let result = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if result.0 == -1 {
            debug_log("GetMessageW 返回错误，退出消息循环");
            break;
        }
        if result.0 == 0 {
            // WM_QUIT
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    app.shutdown();
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
        let _ = UnregisterClassW(w!("RustSerialMonitorWindow"), Some(HINSTANCE(hinstance.0)));
    }
    drop(app);

    Ok(())
}
