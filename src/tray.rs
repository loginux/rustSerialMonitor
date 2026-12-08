//! 托盘图标、右键菜单、窗口消息与串口变化通知。

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE,
    DBT_DEVTYP_DEVICEINTERFACE, DBT_DEVTYP_PORT, DEV_BROADCAST_DEVICEINTERFACE_W,
    DEV_BROADCAST_HDR, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DeleteMenu, DestroyMenu,
    GWLP_USERDATA, GetCursorPos, GetMenuItemCount, GetWindowLongPtrW, HDEVNOTIFY, HICON, HMENU,
    MF_BYPOSITION, MF_GRAYED, MF_POPUP, MF_STRING, PostMessageW, PostQuitMessage,
    RegisterDeviceNotificationW, RegisterWindowMessageW, SetForegroundWindow, TPM_RIGHTBUTTON,
    TrackPopupMenu, UnregisterDeviceNotification, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY,
    WM_DEVICECHANGE, WM_INITMENUPOPUP, WM_NULL, WM_RBUTTONUP, WM_TIMER, WM_USER,
};
use windows::core::{PCWSTR, w};

use crate::notify;
use crate::ports::{Port, PortTracker, natural_sort};
use crate::scanner::{GUID_DEVINTERFACE_COMPORT, scan_ports};
use crate::winutil::{copy_utf16, debug_log, to_wide_nul};

pub const WM_TRAY_CALLBACK: u32 = WM_USER + 1;

const MENU_EXIT: usize = 1;
const MENU_VERSION: usize = 2;
const MENU_PORT_BASE: usize = 1000;

pub struct App {
    hwnd: HWND,
    nid: NOTIFYICONDATAW,
    hmenu: HMENU,
    hsubmenu: HMENU,
    tracker: PortTracker,
    devnotify: Option<HDEVNOTIFY>,
    /// Explorer 重启时广播的消息；收到后需要重新添加托盘图标。
    taskbar_created: u32,
}

impl App {
    pub unsafe fn new(hwnd: HWND, hicon: HICON) -> Self {
        let hmenu = unsafe { CreatePopupMenu() }.expect("CreatePopupMenu 失败");
        let hsubmenu = unsafe { CreatePopupMenu() }.expect("CreatePopupMenu 失败");

        unsafe {
            let _ = AppendMenuW(hmenu, MF_POPUP, hsubmenu.0 as usize, w!("串口列表"));
            let version_text = format!("版本 V{}", env!("CARGO_PKG_VERSION"));
            let version_wide = to_wide_nul(&version_text);
            let _ = AppendMenuW(
                hmenu,
                MF_STRING | MF_GRAYED,
                MENU_VERSION,
                PCWSTR(version_wide.as_ptr()),
            );
            let _ = AppendMenuW(hmenu, MF_STRING, MENU_EXIT, w!("退出"));
        }

        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE | NIF_INFO,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: hicon,
            ..Default::default()
        };
        copy_utf16(&mut nid.szTip, "RustSerialMonitor - 串口监控");

        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                debug_log("Shell_NotifyIconW(NIM_ADD) 失败：托盘图标未显示");
            }
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            if !Shell_NotifyIconW(NIM_SETVERSION, &nid).as_bool() {
                debug_log("Shell_NotifyIconW(NIM_SETVERSION) 失败：使用旧版托盘行为");
            }
        }

        let mut app = Self {
            hwnd,
            nid,
            hmenu,
            hsubmenu,
            tracker: PortTracker::new(),
            devnotify: None,
            taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        };

        unsafe { app.register_device_notification() };

        // 启动基线：只记录，不发通知；失败时下一次成功扫描会静默采纳。
        let baseline = scan_ports().map_err(|err| {
            debug_log(&format!("启动扫描串口失败: {err}"));
            err
        });
        let _ = app.tracker.apply_scan(baseline);

        app
    }

    unsafe fn register_device_notification(&mut self) {
        let filter = DEV_BROADCAST_DEVICEINTERFACE_W {
            dbcc_size: size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
            dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE.0,
            dbcc_classguid: GUID_DEVINTERFACE_COMPORT,
            ..Default::default()
        };

        let result = unsafe {
            RegisterDeviceNotificationW(
                HANDLE(self.hwnd.0),
                &filter as *const _ as *const c_void,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            )
        };
        match result {
            Ok(handle) => self.devnotify = Some(handle),
            Err(err) => debug_log(&format!("注册设备通知失败: {err}")),
        }
    }

    pub fn show_notification(&mut self, title: &str, body: &str) {
        copy_utf16(&mut self.nid.szInfoTitle, title);
        copy_utf16(&mut self.nid.szInfo, body);
        self.nid.dwInfoFlags = NIIF_INFO;
        self.nid.Anonymous.uTimeout = 2000;
        if !unsafe { Shell_NotifyIconW(NIM_MODIFY, &self.nid) }.as_bool() {
            debug_log("Shell_NotifyIconW(NIM_MODIFY) 失败：通知未显示");
        }
    }

    /// 扫描 → diff → 弹通知。扫描失败时保持现状。
    pub fn poll(&mut self) {
        let scan = scan_ports().map_err(|err| {
            debug_log(&format!("扫描串口失败: {err}"));
            err
        });
        let events = self.tracker.apply_scan(scan);
        if let Some(notification) = notify::format_events(&events) {
            self.show_notification(&notification.title, &notification.body);
        }
    }

    fn update_port_menu(&mut self) {
        unsafe {
            let count = GetMenuItemCount(Some(self.hsubmenu));
            for _ in 0..count.max(0) {
                let _ = DeleteMenu(self.hsubmenu, 0, MF_BYPOSITION);
            }

            let mut ports: Vec<Port> = match scan_ports() {
                Ok(map) => map.into_values().collect(),
                Err(err) => {
                    debug_log(&format!("刷新菜单时扫描串口失败: {err}"));
                    let _ = AppendMenuW(self.hsubmenu, MF_STRING | MF_GRAYED, 0, w!("(扫描失败)"));
                    return;
                }
            };
            natural_sort(&mut ports);

            if ports.is_empty() {
                let _ = AppendMenuW(self.hsubmenu, MF_STRING | MF_GRAYED, 0, w!("(无串口)"));
            } else {
                for (index, port) in ports.iter().enumerate() {
                    let text = to_wide_nul(&port.display());
                    let _ = AppendMenuW(
                        self.hsubmenu,
                        MF_STRING,
                        MENU_PORT_BASE + index,
                        PCWSTR(text.as_ptr()),
                    );
                }
            }
        }
    }

    fn show_context_menu(&mut self) {
        unsafe {
            let mut point = POINT::default();
            let _ = GetCursorPos(&mut point);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(
                self.hmenu,
                TPM_RIGHTBUTTON,
                point.x,
                point.y,
                Some(0),
                self.hwnd,
                None,
            );
            // 托盘菜单的经典怪癖：必须发一个 WM_NULL，否则菜单可能关不掉。
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }

    fn on_tray_callback(&mut self, lparam: LPARAM) {
        // 版本 4 时低 16 位是通知事件；旧版时就是鼠标消息。
        let event = (lparam.0 as u32) & 0xFFFF;
        if event == WM_CONTEXTMENU || event == WM_RBUTTONUP {
            self.show_context_menu();
        }
    }

    fn on_command(&mut self, wparam: WPARAM) {
        let id = wparam.0 & 0xFFFF;
        if id == MENU_EXIT {
            unsafe { PostQuitMessage(0) };
        }
        // 版本项与串口项保持原行为：不做动作。
    }

    fn on_init_menu_popup(&mut self, wparam: WPARAM) {
        if wparam.0 == self.hsubmenu.0 as usize {
            self.update_port_menu();
        }
    }

    fn on_device_change(&mut self, wparam: WPARAM, lparam: LPARAM) {
        let event = wparam.0 as u32;
        if event != DBT_DEVICEARRIVAL && event != DBT_DEVICEREMOVECOMPLETE {
            return;
        }
        if lparam.0 == 0 {
            self.poll();
            return;
        }

        unsafe {
            let header = &*(lparam.0 as *const DEV_BROADCAST_HDR);
            match header.dbch_devicetype {
                DBT_DEVTYP_DEVICEINTERFACE => {
                    let interface = &*(lparam.0 as *const DEV_BROADCAST_DEVICEINTERFACE_W);
                    if interface.dbcc_classguid == GUID_DEVINTERFACE_COMPORT {
                        self.poll();
                    }
                }
                DBT_DEVTYP_PORT => self.poll(),
                _ => {}
            }
        }
    }

    /// Explorer 重启后重新添加托盘图标。
    fn readd_tray_icon(&mut self) {
        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &self.nid).as_bool() {
                debug_log("Explorer 重启后重新添加托盘图标失败");
                return;
            }
            self.nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            if !Shell_NotifyIconW(NIM_SETVERSION, &self.nid).as_bool() {
                debug_log("Explorer 重启后设置托盘版本失败");
            }
        }
    }

    /// 退出前清理托盘图标、菜单和设备通知。
    pub fn shutdown(&mut self) {
        unsafe {
            if let Some(handle) = self.devnotify.take() {
                let _ = UnregisterDeviceNotification(handle);
            }
            if !Shell_NotifyIconW(NIM_DELETE, &self.nid).as_bool() {
                debug_log("Shell_NotifyIconW(NIM_DELETE) 失败：托盘图标可能残留");
            }
            let _ = DestroyMenu(self.hmenu);
        }
    }
}

pub unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let app_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
        let mut app = app_ptr.as_mut();

        if let Some(app) = app.as_mut()
            && app.taskbar_created != 0
            && msg == app.taskbar_created
        {
            app.readd_tray_icon();
            return LRESULT(0);
        }

        match msg {
            WM_TRAY_CALLBACK => {
                if let Some(app) = app {
                    app.on_tray_callback(lparam);
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                if let Some(app) = app {
                    app.on_command(wparam);
                }
                LRESULT(0)
            }
            WM_INITMENUPOPUP => {
                if let Some(app) = app {
                    app.on_init_menu_popup(wparam);
                }
                LRESULT(0)
            }
            WM_DEVICECHANGE => {
                if let Some(app) = app {
                    app.on_device_change(wparam, lparam);
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if let Some(app) = app {
                    app.poll();
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                // 不调用 DefWindowProc：保留窗口，让主循环统一做托盘清理。
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
