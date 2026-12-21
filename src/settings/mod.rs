// 用户设置：保存目录、全局快捷键、默认导出行为与开机自启（ROADMAP #12）。
// 配置以 JSON 存于用户配置目录；损坏时回退默认值并带可展示的提示文案。

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::export::ExportOptions;
use crate::platform::hotkey::HotkeySpec;

/// 设置文件相对用户配置目录的路径。
const SETTINGS_DIR: &str = "litecapper";
const SETTINGS_FILE: &str = "settings.json";

/// 用户设置。字段含义见 `.agents/configuration.md`「用户设置」。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// 自定义 PNG 保存目录；`None` 表示使用系统「图片」目录下的 `litecapper`。
    pub save_dir: Option<PathBuf>,
    /// 进入区域截图的全局快捷键。
    pub hotkey: HotkeySpec,
    /// 导出时是否同时复制到剪贴板。
    pub copy_to_clipboard: bool,
    /// 是否开机自启（Windows 注册表 Run 项）。
    pub autostart: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            save_dir: None,
            hotkey: HotkeySpec::default(),
            copy_to_clipboard: true,
            autostart: false,
        }
    }
}

impl Settings {
    /// 转成导出模块使用的选项快照。
    pub fn export_options(&self) -> ExportOptions {
        ExportOptions {
            save_dir: self.save_dir.clone(),
            copy_to_clipboard: self.copy_to_clipboard,
        }
    }
}

/// 配置文件的结构：快捷键用文本保存，便于手改与兼容。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
struct SettingsFile {
    save_dir: Option<PathBuf>,
    hotkey: String,
    copy_to_clipboard: bool,
    autostart: bool,
}

impl Default for SettingsFile {
    fn default() -> Self {
        let defaults = Settings::default();
        Self {
            save_dir: defaults.save_dir,
            hotkey: defaults.hotkey.to_string(),
            copy_to_clipboard: defaults.copy_to_clipboard,
            autostart: defaults.autostart,
        }
    }
}

/// 解析配置文本的结果：设置值可能已部分回退，`warning` 说明原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedSettings {
    pub settings: Settings,
    pub warning: Option<String>,
}

/// 读取设置文件的结果：设置值与可选提示（文件损坏、读取失败等）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsLoad {
    pub settings: Settings,
    pub warning: Option<String>,
}

/// 设置读写失败。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsError {
    /// 配置文本无法解析（类型错误、JSON 语法错误等）。
    Corrupt(String),
    /// 序列化或文件读写失败。
    Io(String),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingsError::Corrupt(message) => write!(f, "设置文件损坏：{message}"),
            SettingsError::Io(message) => write!(f, "读写设置文件失败：{message}"),
        }
    }
}

impl std::error::Error for SettingsError {}

/// 解析配置文本：JSON 损坏返回错误；仅快捷键非法时保留其他字段并回退默认快捷键。
pub fn parse_json(text: &str) -> Result<ParsedSettings, SettingsError> {
    let raw: SettingsFile =
        serde_json::from_str(text).map_err(|err| SettingsError::Corrupt(err.to_string()))?;
    let mut warning = None;
    let hotkey = match HotkeySpec::parse(&raw.hotkey) {
        Ok(spec) => spec,
        Err(err) => {
            warning = Some(format!(
                "设置中的全局快捷键无效（{err}），已回退为默认 {}",
                HotkeySpec::default()
            ));
            HotkeySpec::default()
        }
    };
    let save_dir = raw.save_dir.filter(|path| !path.as_os_str().is_empty());
    Ok(ParsedSettings {
        settings: Settings {
            save_dir,
            hotkey,
            copy_to_clipboard: raw.copy_to_clipboard,
            autostart: raw.autostart,
        },
        warning,
    })
}

/// 把设置序列化为可读 JSON 文本。
pub fn to_json(settings: &Settings) -> Result<String, SettingsError> {
    let raw = SettingsFile {
        save_dir: settings.save_dir.clone(),
        hotkey: settings.hotkey.to_string(),
        copy_to_clipboard: settings.copy_to_clipboard,
        autostart: settings.autostart,
    };
    let mut text =
        serde_json::to_string_pretty(&raw).map_err(|err| SettingsError::Io(err.to_string()))?;
    text.push('\n');
    Ok(text)
}

/// 从配置文本构造设置，任何损坏都回退默认值并说明原因。
pub fn parse_with_fallback(text: &str) -> SettingsLoad {
    match parse_json(text) {
        Ok(parsed) => SettingsLoad {
            settings: parsed.settings,
            warning: parsed.warning,
        },
        Err(err) => {
            let defaults = Settings::default();
            SettingsLoad {
                warning: Some(format!("{err}，已回退默认设置")),
                settings: defaults,
            }
        }
    }
}

/// 读取设置文件：不存在时静默使用默认值，损坏或读取失败回退默认值并带提示。
pub fn load_from(path: &Path) -> SettingsLoad {
    match std::fs::read_to_string(path) {
        Ok(text) => parse_with_fallback(&text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => SettingsLoad {
            settings: Settings::default(),
            warning: None,
        },
        Err(err) => SettingsLoad {
            settings: Settings::default(),
            warning: Some(format!(
                "读取设置文件 {} 失败（{err}），已回退默认设置",
                path.display()
            )),
        },
    }
}

/// 保存设置：创建目录后先写临时文件再替换，避免写入中断留下半截配置。
pub fn save_to(path: &Path, settings: &Settings) -> Result<(), SettingsError> {
    let text = to_json(settings)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            SettingsError::Io(format!("创建配置目录 {} 失败：{err}", parent.display()))
        })?;
    }
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, text)
        .map_err(|err| SettingsError::Io(format!("写入 {} 失败：{err}", temp.display())))?;
    std::fs::rename(&temp, path).map_err(|err| {
        let _ = std::fs::remove_file(&temp);
        SettingsError::Io(format!("替换设置文件 {} 失败：{err}", path.display()))
    })
}

/// 按环境变量定位设置文件的完整路径。
///
/// 优先 `%APPDATA%`，其次 `$XDG_CONFIG_HOME`，再次 `$HOME/.config`；都缺失返回 `None`。
pub fn settings_path_from(
    appdata: Option<OsString>,
    xdg_config_home: Option<OsString>,
    home: Option<OsString>,
) -> Option<PathBuf> {
    let base = appdata
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            xdg_config_home
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| {
            home.filter(|value| !value.is_empty())
                .map(|value| PathBuf::from(value).join(".config"))
        })?;
    Some(base.join(SETTINGS_DIR).join(SETTINGS_FILE))
}

/// 从当前进程环境定位设置文件路径。
pub fn default_settings_path() -> Option<PathBuf> {
    settings_path_from(
        std::env::var_os("APPDATA"),
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
    )
}
