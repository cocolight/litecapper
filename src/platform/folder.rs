// 原生文件夹选择框：SHBrowseForFolderW（ROADMAP #12，仅 Windows）。

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::{HWND, RPC_E_CHANGED_MODE};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows_sys::Win32::UI::Shell::{
    BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW,
};

use super::PlatformError;

/// 弹出文件夹选择框，返回所选目录；用户取消返回 `Ok(None)`。
pub fn pick_folder(owner_hwnd: Option<isize>) -> Result<Option<PathBuf>, PlatformError> {
    let owner: HWND = owner_hwnd
        .map(|hwnd| hwnd as HWND)
        .unwrap_or(std::ptr::null_mut());
    let init_hr = unsafe {
        CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        )
    };
    if init_hr < 0 && init_hr != RPC_E_CHANGED_MODE {
        return Err(PlatformError::FolderFailed(format!(
            "初始化 COM 失败（0x{:08X}）",
            init_hr as u32
        )));
    }
    let needs_uninit = init_hr >= 0;
    let result = browse(owner);
    if needs_uninit {
        unsafe {
            CoUninitialize();
        }
    }
    result
}

fn browse(owner: HWND) -> Result<Option<PathBuf>, PlatformError> {
    let title: Vec<u16> = "选择 PNG 保存目录\0".encode_utf16().collect();
    let mut display_name = [0u16; 260];
    let info = BROWSEINFOW {
        hwndOwner: owner,
        pidlRoot: std::ptr::null_mut(),
        pszDisplayName: display_name.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        lpfn: None,
        lParam: 0,
        iImage: 0,
    };
    let pidl = unsafe { SHBrowseForFolderW(&info) };
    if pidl.is_null() {
        return Ok(None);
    }
    let mut path_buf = [0u16; 260];
    let ok = unsafe { SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) };
    unsafe {
        CoTaskMemFree(pidl.cast());
    }
    if ok == 0 {
        return Err(PlatformError::FolderFailed(
            "无法读取所选目录路径".to_string(),
        ));
    }
    let len = path_buf
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(path_buf.len());
    Ok(Some(PathBuf::from(OsString::from_wide(&path_buf[..len]))))
}
