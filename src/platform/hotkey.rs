// 全局快捷键规格：跨平台纯逻辑，负责文本解析/显示与 Slint 按键事件归一化（ROADMAP #12）。
// 不依赖 global-hotkey 类型或 Slint 类型，Windows 侧再把 HotkeySpec 映射到平台 API。

use std::fmt;
use std::str::FromStr;

/// 支持的主键：A-Z、0-9、F1-F12。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyKey {
    /// 字母键，始终存大写形式。
    Letter(char),
    /// 数字键 0-9。
    Digit(u8),
    /// 功能键 F1-F12。
    Function(u8),
}

impl fmt::Display for HotkeyKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HotkeyKey::Letter(letter) => write!(f, "{letter}"),
            HotkeyKey::Digit(digit) => write!(f, "{digit}"),
            HotkeyKey::Function(number) => write!(f, "F{number}"),
        }
    }
}

/// 全局快捷键组合：修饰键 + 一个主键。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotkeySpec {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: HotkeyKey,
}

impl Default for HotkeySpec {
    /// 默认快捷键 `Ctrl+Alt+S`（与 ADR-0007 一致）。
    fn default() -> Self {
        Self {
            ctrl: true,
            alt: true,
            shift: false,
            win: false,
            key: HotkeyKey::Letter('S'),
        }
    }
}

impl HotkeySpec {
    /// 至少含一个主修饰键（Ctrl / Alt / Win）：只按 Shift 会劫持正常打字。
    fn has_primary_modifier(&self) -> bool {
        self.ctrl || self.alt || self.win
    }

    /// 从文本解析快捷键，例如 `Ctrl+Alt+S`、`Win+Shift+F1`。
    pub fn parse(text: &str) -> Result<Self, HotkeyError> {
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut win = false;
        let mut key: Option<HotkeyKey> = None;

        for token in text.split('+') {
            let token = token.trim();
            if token.is_empty() {
                return Err(HotkeyError::InvalidFormat(text.to_string()));
            }
            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" => alt = true,
                "shift" => shift = true,
                "win" | "meta" | "super" => win = true,
                _ => {
                    let parsed = parse_key(token)
                        .ok_or_else(|| HotkeyError::UnsupportedKey(token.to_string()))?;
                    if key.replace(parsed).is_some() {
                        return Err(HotkeyError::InvalidFormat(text.to_string()));
                    }
                }
            }
        }

        let key = key.ok_or_else(|| HotkeyError::InvalidFormat(text.to_string()))?;
        let spec = Self {
            ctrl,
            alt,
            shift,
            win,
            key,
        };
        if !spec.has_primary_modifier() {
            return Err(HotkeyError::MissingModifier);
        }
        Ok(spec)
    }

    /// 把一次 Slint 按键事件归一化为快捷键。
    ///
    /// Slint 的 `KeyEvent.text` 对特殊键使用约定码：F1-F12 为 `\u{F704}`..`\u{F70F}`，
    /// 修饰键本身为 `\u{0010}`..`\u{0018}`，Esc 为 `\u{001b}`。
    pub fn from_key_event(text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> KeyRecord {
        if text == "\u{1b}" {
            return KeyRecord::Cancel;
        }
        if is_modifier_code(text) {
            return KeyRecord::Waiting;
        }
        let Some(key) = parse_recorded_key(text) else {
            return KeyRecord::Rejected(format!(
                "不支持的按键：只支持 A-Z、0-9 与 F1-F12（收到 {text:?}）"
            ));
        };
        let spec = Self {
            ctrl,
            alt,
            shift,
            win,
            key,
        };
        if !spec.has_primary_modifier() {
            return KeyRecord::Rejected("快捷键需至少包含一个 Ctrl、Alt 或 Win 修饰键".to_string());
        }
        KeyRecord::Hotkey(spec)
    }
}

impl fmt::Display for HotkeySpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts: Vec<String> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.win {
            parts.push("Win".to_string());
        }
        parts.push(self.key.to_string());
        write!(f, "{}", parts.join("+"))
    }
}

impl FromStr for HotkeySpec {
    type Err = HotkeyError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// 生成 global-hotkey 能解析的文本形式（Win 修饰键对应 Super）。
pub fn global_hotkey_text(spec: &HotkeySpec) -> String {
    let mut parts = Vec::new();
    if spec.ctrl {
        parts.push("Ctrl".to_string());
    }
    if spec.alt {
        parts.push("Alt".to_string());
    }
    if spec.shift {
        parts.push("Shift".to_string());
    }
    if spec.win {
        parts.push("Super".to_string());
    }
    let key = match spec.key {
        HotkeyKey::Letter(letter) => format!("Key{letter}"),
        HotkeyKey::Digit(digit) => format!("Digit{digit}"),
        HotkeyKey::Function(number) => format!("F{number}"),
    };
    parts.push(key);
    parts.join("+")
}

/// 一次按键事件归一化的结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyRecord {
    /// 得到合法快捷键。
    Hotkey(HotkeySpec),
    /// 只按下了修饰键或 CapsLock 等编码，继续等待主键。
    Waiting,
    /// 按 Esc 取消录制。
    Cancel,
    /// 不接受该按键，带面向用户的提示。
    Rejected(String),
}

/// 快捷键解析或录制失败。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyError {
    /// 文本不是「修饰键 + 主键」的合法组合。
    InvalidFormat(String),
    /// 主键不在支持范围。
    UnsupportedKey(String),
    /// 缺少 Ctrl / Alt / Win 修饰键。
    MissingModifier,
}

impl fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HotkeyError::InvalidFormat(text) => {
                write!(f, "快捷键格式不正确：{text}（示例：Ctrl+Alt+S）")
            }
            HotkeyError::UnsupportedKey(key) => {
                write!(f, "不支持的快捷键：{key}（主键限 A-Z、0-9、F1-F12）")
            }
            HotkeyError::MissingModifier => {
                write!(f, "快捷键需至少包含一个 Ctrl、Alt 或 Win 修饰键")
            }
        }
    }
}

impl std::error::Error for HotkeyError {}

/// 解析文本形式的主键（不区分大小写）。
fn parse_key(token: &str) -> Option<HotkeyKey> {
    let upper = token.to_ascii_uppercase();
    let mut chars = upper.chars();
    let first = chars.next()?;
    if chars.next().is_none() {
        if first.is_ascii_alphabetic() {
            return Some(HotkeyKey::Letter(first));
        }
        if first.is_ascii_digit() {
            return Some(HotkeyKey::Digit(first.to_digit(10)? as u8));
        }
        return None;
    }
    if let Some(number) = upper.strip_prefix('F').and_then(|n| n.parse::<u8>().ok())
        && (1..=12).contains(&number)
    {
        return Some(HotkeyKey::Function(number));
    }
    None
}

/// 解析录制到的主键文本。
fn parse_recorded_key(text: &str) -> Option<HotkeyKey> {
    let mut chars = text.chars();
    let first = chars.next()?;
    if chars.next().is_none() {
        if first.is_ascii_alphabetic() {
            return Some(HotkeyKey::Letter(first.to_ascii_uppercase()));
        }
        if first.is_ascii_digit() {
            return Some(HotkeyKey::Digit(first.to_digit(10)? as u8));
        }
        let code = first as u32;
        if (0xF704..=0xF70F).contains(&code) {
            return Some(HotkeyKey::Function((code - 0xF704 + 1) as u8));
        }
        return None;
    }
    None
}

/// Slint 对单独按下的修饰键（含 AltGr、CapsLock）使用的控制码。
fn is_modifier_code(text: &str) -> bool {
    matches!(
        text,
        "\u{0010}"
            | "\u{0011}"
            | "\u{0012}"
            | "\u{0013}"
            | "\u{0014}"
            | "\u{0015}"
            | "\u{0016}"
            | "\u{0017}"
            | "\u{0018}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkey_displays_ctrl_alt_s() {
        assert_eq!(HotkeySpec::default().to_string(), "Ctrl+Alt+S");
    }

    #[test]
    fn parse_roundtrips_display_text() {
        let spec = HotkeySpec::parse("Ctrl+Alt+S").unwrap();
        assert_eq!(spec, HotkeySpec::default());
        let spec = HotkeySpec::parse("win+shift+f1").unwrap();
        assert_eq!(spec.to_string(), "Shift+Win+F1");
        assert_eq!(
            HotkeySpec::parse("Ctrl+1").unwrap().key,
            HotkeyKey::Digit(1)
        );
    }

    #[test]
    fn parse_rejects_missing_primary_modifier_and_unknown_key() {
        assert_eq!(
            HotkeySpec::parse("Shift+S").unwrap_err(),
            HotkeyError::MissingModifier
        );
        assert_eq!(
            HotkeySpec::parse("Ctrl+F13").unwrap_err(),
            HotkeyError::UnsupportedKey("F13".to_string())
        );
        assert!(HotkeySpec::parse("Ctrl+Alt").is_err());
    }

    #[test]
    fn record_maps_letters_digits_and_function_keys() {
        assert_eq!(
            HotkeySpec::from_key_event("s", true, true, false, false),
            KeyRecord::Hotkey(HotkeySpec::default())
        );
        assert_eq!(
            HotkeySpec::from_key_event("S", true, false, true, false),
            KeyRecord::Hotkey(HotkeySpec {
                ctrl: true,
                alt: false,
                shift: true,
                win: false,
                key: HotkeyKey::Letter('S'),
            })
        );
        assert_eq!(
            HotkeySpec::from_key_event("7", false, true, false, false),
            KeyRecord::Hotkey(HotkeySpec {
                ctrl: false,
                alt: true,
                shift: false,
                win: false,
                key: HotkeyKey::Digit(7),
            })
        );
        assert_eq!(
            HotkeySpec::from_key_event("\u{F704}", true, true, false, false),
            KeyRecord::Hotkey(HotkeySpec {
                ctrl: true,
                alt: true,
                shift: false,
                win: false,
                key: HotkeyKey::Function(1),
            })
        );
    }

    #[test]
    fn record_waits_on_modifier_and_cancels_on_escape() {
        assert_eq!(
            HotkeySpec::from_key_event("\u{0011}", true, false, false, false),
            KeyRecord::Waiting
        );
        assert_eq!(
            HotkeySpec::from_key_event("\u{001b}", true, false, false, false),
            KeyRecord::Cancel
        );
    }

    #[test]
    fn record_rejects_bare_key_and_shift_only_combo() {
        assert!(matches!(
            HotkeySpec::from_key_event("s", false, false, false, false),
            KeyRecord::Rejected(_)
        ));
        assert!(matches!(
            HotkeySpec::from_key_event("S", false, false, true, false),
            KeyRecord::Rejected(_)
        ));
        assert!(matches!(
            HotkeySpec::from_key_event("!", true, false, true, false),
            KeyRecord::Rejected(_)
        ));
    }
}
