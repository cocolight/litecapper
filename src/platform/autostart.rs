// 开机自启：读写当前用户注册表 Run 项（ROADMAP #12，仅 Windows）。
// 值名与命令行格式见 `platform::AUTOSTART_VALUE_NAME` / `platform::autostart_command`。

use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    RegSetValueExW,
};

use super::{AUTOSTART_KEY_PATH, AUTOSTART_VALUE_NAME, PlatformError, autostart_command};

/// 按开关注册或移除开机自启；关闭时注册表值不存在也视为成功。
pub fn set_autostart(enabled: bool) -> Result<(), PlatformError> {
    let command = if enabled {
        let exe = std::env::current_exe()
            .map_err(|err| PlatformError::AutostartFailed(format!("获取程序路径失败：{err}")))?;
        let exe = exe.to_str().ok_or_else(|| {
            PlatformError::AutostartFailed(format!("程序路径不是有效 UTF-8：{}", exe.display()))
        })?;
        Some(wide(&autostart_command(exe)))
    } else {
        None
    };

    let subkey = wide(AUTOSTART_KEY_PATH);
    let mut key: HKEY = std::ptr::null_mut();
    let open_status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if open_status != 0 {
        return Err(PlatformError::AutostartFailed(format!(
            "打开注册表启动项失败（错误码 {open_status}）"
        )));
    }

    let result = match command {
        Some(command) => {
            let value_name = wide(AUTOSTART_VALUE_NAME);
            let status = unsafe {
                RegSetValueExW(
                    key,
                    value_name.as_ptr(),
                    0,
                    REG_SZ,
                    command.as_ptr().cast(),
                    (command.len() * std::mem::size_of::<u16>()) as u32,
                )
            };
            write_result(status, "写入开机自启项失败")
        }
        None => {
            let value_name = wide(AUTOSTART_VALUE_NAME);
            let status = unsafe { RegDeleteValueW(key, value_name.as_ptr()) };
            if status == 0 || status == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                write_result(status, "移除开机自启项失败")
            }
        }
    };
    unsafe {
        RegCloseKey(key);
    }
    result
}

fn write_result(status: WIN32_ERROR, context: &str) -> Result<(), PlatformError> {
    if status == 0 {
        Ok(())
    } else {
        Err(PlatformError::AutostartFailed(format!(
            "{context}（错误码 {status}）"
        )))
    }
}

fn wide(text: &str) -> Vec<u16> {
    std::ffi::OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}
