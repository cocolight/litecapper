// 原生 Windows 托盘：隐藏窗口接收外壳通知，Shell_NotifyIcon 负责注册，
// 右键菜单由 Win32 弹出菜单绘制。注册失败可重试，不把瞬时外壳不可用当成致命错误。

use std::ffi::c_void;
use std::io;
use std::mem::{size_of, zeroed};
use std::ptr;
use std::sync::Arc;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, GetDC, ReleaseDC,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, HICON, ICONINFO,
    KillTimer, MF_SEPARATOR, MF_STRING, PostMessageW, RegisterClassExW, RegisterWindowMessageW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenuEx, WM_APP, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};

use super::{
    MENU_ID_QUIT, PlatformEvent, TRAY_ICON_SIZE, TRAY_MENU, event_from_menu_id, tray_icon_rgba,
};

const TRAY_ICON_ID: u32 = 1;
const WM_TRAY_CALLBACK: u32 = WM_APP + 0x51;
const TIMER_RETRY: usize = 1;
const RETRY_INTERVAL_MS: u32 = 1_000;
const CLASS_ALREADY_EXISTS: i32 = 1410;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 托盘通知目标：隐藏窗口、图标与重试状态。
struct TrayState {
    hwnd: HWND,
    icon: HICON,
    callback: Arc<dyn Fn(PlatformEvent) + Send + Sync>,
    tooltip: String,
    registered: bool,
    retry_timer: usize,
    taskbar_created: u32,
}

impl TrayState {
    fn fill_notify_data(&self, flags: u32) -> NOTIFYICONDATAW {
        let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.hwnd;
        data.uID = TRAY_ICON_ID;
        data.uFlags = flags;
        data.uCallbackMessage = WM_TRAY_CALLBACK;
        data.hIcon = self.icon;
        for (slot, unit) in data
            .szTip
            .iter_mut()
            .take(127)
            .zip(self.tooltip.encode_utf16())
        {
            *slot = unit;
        }
        data
    }

    /// 尝试 NIM_ADD；尚未注册时由定时器持续重试，外壳重启后由 TaskbarCreated 再次触发。
    fn try_register(&mut self) -> Result<(), io::Error> {
        let data = self.fill_notify_data(NIF_MESSAGE | NIF_ICON | NIF_TIP);
        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) } != 0;
        if added {
            self.registered = true;
            self.stop_retry();
            return Ok(());
        }
        self.registered = false;
        let error = io::Error::last_os_error();
        self.ensure_retry();
        Err(error)
    }

    fn ensure_retry(&mut self) {
        if self.retry_timer == 0 {
            self.retry_timer = unsafe { SetTimer(self.hwnd, TIMER_RETRY, RETRY_INTERVAL_MS, None) };
        }
    }

    fn stop_retry(&mut self) {
        if self.retry_timer != 0 {
            unsafe {
                KillTimer(self.hwnd, self.retry_timer);
            }
            self.retry_timer = 0;
        }
    }
}

/// 托盘图标所有者；构造失败才会返回错误，瞬时注册失败在后台重试。
pub struct TrayIcon {
    state: *mut TrayState,
}

impl TrayIcon {
    pub fn new(
        callback: Arc<dyn Fn(PlatformEvent) + Send + Sync>,
        tooltip: &str,
    ) -> Result<Self, io::Error> {
        let icon = create_icon()
            .map_err(|err| io::Error::new(err.kind(), format!("创建托盘图标失败：{err}")))?;
        let hwnd = match create_tray_window() {
            Ok(hwnd) => hwnd,
            Err(err) => {
                unsafe {
                    DestroyIcon(icon);
                }
                return Err(io::Error::new(
                    err.kind(),
                    format!("创建托盘消息窗口失败：{err}"),
                ));
            }
        };
        let taskbar_created = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        let state = Box::new(TrayState {
            hwnd,
            icon,
            callback,
            tooltip: tooltip.to_string(),
            registered: false,
            retry_timer: 0,
            taskbar_created,
        });
        let raw = Box::into_raw(state);
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
            change_window_message_filter_ex(hwnd, taskbar_created);
        }
        let mut tray = Self { state: raw };
        // 首次注册失败（例如 Explorer 尚未就绪或外壳暂不可用）不丢弃图标：
        // 保留窗口与 GDI 资源，由定时器或 TaskbarCreated 继续注册。
        let _ = tray.register_now();
        Ok(tray)
    }

    fn register_now(&mut self) -> Result<(), io::Error> {
        // SAFETY: state 指向构造后一直存活的 Box，析构前不会释放。
        unsafe { (&mut *self.state).try_register() }
    }

    /// 更新悬停提示；未注册时只更新内存文案，等待后续重试使用最新提示。
    pub fn set_tooltip(&self, tooltip: impl AsRef<str>) -> Result<(), io::Error> {
        let state = unsafe { &mut *self.state };
        state.tooltip = tooltip.as_ref().to_string();
        if !state.registered {
            return Ok(());
        }
        let data = state.fill_notify_data(NIF_TIP);
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        state.registered = false;
        state.ensure_retry();
        Err(error)
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let state = unsafe { &mut *self.state };
        if state.registered {
            let data = state.fill_notify_data(NIF_ICON);
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            }
            state.registered = false;
        }
        state.stop_retry();
        unsafe {
            SetWindowLongPtrW(state.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(state.hwnd);
            DestroyIcon(state.icon);
            drop(Box::from_raw(self.state));
        }
    }
}

/// 让 TaskbarCreated 能穿过 UIPI；失败不影响普通权限进程的消息接收。
unsafe fn change_window_message_filter_ex(hwnd: HWND, message: u32) {
    if message == 0 {
        return;
    }
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::ChangeWindowMessageFilterEx(
            hwnd,
            message,
            windows_sys::Win32::UI::WindowsAndMessaging::MSGFLT_ALLOW,
            ptr::null_mut(),
        );
    }
}

fn create_tray_window() -> Result<HWND, io::Error> {
    let class_name = wide("LitecapperTrayWindow");
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(tray_window_proc),
        hInstance: hinstance,
        lpszClassName: class_name.as_ptr(),
        ..unsafe { zeroed() }
    };
    unsafe {
        if RegisterClassExW(&class) == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(CLASS_ALREADY_EXISTS) {
                return Err(error);
            }
        }
        let window_name = wide("LitecapperTrayWindow");
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            window_name.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(hwnd)
    }
}

/// 代码生成的圆形托盘图标转为带 AND 掩码的 32 位 HICON。
fn create_icon() -> Result<HICON, io::Error> {
    let size = TRAY_ICON_SIZE as usize;
    let rgba = tray_icon_rgba();
    if rgba.len() != size * size * 4 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "托盘图标缓冲区尺寸不符",
        ));
    }
    let mut bgra = Vec::with_capacity(rgba.len());
    for pixel in rgba.as_chunks::<4>().0 {
        let alpha = u32::from(pixel[3]);
        bgra.push((u32::from(pixel[2]) * alpha / 255) as u8);
        bgra.push((u32::from(pixel[1]) * alpha / 255) as u8);
        bgra.push((u32::from(pixel[0]) * alpha / 255) as u8);
        bgra.push(pixel[3]);
    }

    // 1bpp AND 掩码：1 表示透明；GDI 位图按自下而上存储。
    let stride = size.div_ceil(32) * 4;
    let mut mask = vec![0u8; stride * size];
    for y in 0..size {
        let target_row = size - 1 - y;
        for x in 0..size {
            let alpha = rgba[(y * size + x) * 4 + 3];
            if alpha < 128 {
                mask[target_row * stride + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }

    let hdc = unsafe { GetDC(ptr::null_mut()) };
    if hdc.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut bits: *mut c_void = ptr::null_mut();
    let mut info: BITMAPINFO = unsafe { zeroed() };
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size as i32,
        biHeight: -(size as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..unsafe { zeroed() }
    };
    let color =
        unsafe { CreateDIBSection(hdc, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0) };
    unsafe {
        ReleaseDC(ptr::null_mut(), hdc);
    }
    if color.is_null() || bits.is_null() {
        if !color.is_null() {
            unsafe {
                DeleteObject(color);
            }
        }
        return Err(io::Error::last_os_error());
    }
    unsafe {
        ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len());
    }
    let mask_handle = unsafe {
        CreateBitmap(
            size as i32,
            size as i32,
            1,
            1,
            mask.as_ptr().cast::<c_void>(),
        )
    };
    if mask_handle.is_null() {
        unsafe {
            DeleteObject(color);
        }
        return Err(io::Error::last_os_error());
    }
    let icon_info = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask_handle,
        hbmColor: color,
    };
    let icon = unsafe { CreateIconIndirect(&icon_info) };
    let error = io::Error::last_os_error();
    unsafe {
        DeleteObject(mask_handle);
        DeleteObject(color);
    }
    if icon.is_null() {
        return Err(error);
    }
    Ok(icon)
}

unsafe extern "system" fn tray_window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut TrayState;
    if pointer.is_null() {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }
    let state = unsafe { &mut *pointer };
    if message == WM_TRAY_CALLBACK {
        match (lparam as u32) & 0xFFFF {
            WM_LBUTTONUP => (state.callback)(PlatformEvent::ShowWindow),
            WM_RBUTTONUP => show_menu(hwnd, state),
            _ => {}
        }
        return 0;
    }
    if message == WM_TIMER && wparam == state.retry_timer {
        let _ = state.try_register();
        return 0;
    }
    if state.taskbar_created != 0 && message == state.taskbar_created {
        // Explorer 重启后旧通知已消失，重新执行 NIM_ADD；失败则继续定时重试。
        state.registered = false;
        let _ = state.try_register();
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn show_menu(hwnd: HWND, state: &TrayState) {
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    for (index, entry) in TRAY_MENU.iter().enumerate() {
        if entry.id == MENU_ID_QUIT {
            unsafe {
                AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            }
        }
        let label = wide(entry.label);
        unsafe {
            AppendMenuW(menu, MF_STRING, index + 1, label.as_ptr());
        }
    }
    let mut point = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut point) } == 0 {
        unsafe {
            DestroyMenu(menu);
        }
        return;
    }
    unsafe {
        SetForegroundWindow(hwnd);
        let selected = TrackPopupMenuEx(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            point.x,
            point.y,
            hwnd,
            ptr::null(),
        );
        let _ = PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        if selected > 0
            && let Some(entry) = TRAY_MENU.get(selected as usize - 1)
            && let Some(action) = event_from_menu_id(entry.id)
        {
            (state.callback)(action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_rgba_creates_native_icon_handle() {
        let icon = create_icon().expect("GDI 图标应由现有 RGBA 图案创建");
        assert!(!icon.is_null());
        unsafe {
            DestroyIcon(icon);
        }
    }

    #[test]
    fn tray_window_is_created_hidden() {
        let hwnd = create_tray_window().expect("托盘消息窗口应可创建");
        assert!(!hwnd.is_null());
        assert_eq!(
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd) },
            0,
            "托盘消息窗口不得出现在桌面或任务栏"
        );
        unsafe {
            DestroyWindow(hwnd);
        }
    }
}
