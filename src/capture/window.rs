// 窗口选择截图的纯逻辑：可见窗口描述、与冻结帧求交、最上层命中测试。
// 不依赖平台 API 与 Slint，坐标统一为屏幕物理像素或冻结帧局部物理像素（ADR-0009）。

use crate::region::Region;

use crate::region::logical_to_physical;

/// 一个可作为截图目标的可见顶层窗口。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    /// 平台窗口标识（Windows 为 HWND 数值）。
    pub id: u32,
    /// 所属进程 id，用于排除本进程自身窗口。
    pub pid: u32,
    pub title: String,
    pub app_name: String,
    /// 窗口可见边界的左/上角（屏幕物理像素）。
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl WindowInfo {
    /// 用于状态提示的窗口名：优先标题，其次应用名，都为空时回退「窗口」。
    pub fn display_name(&self) -> &str {
        if !self.title.is_empty() {
            &self.title
        } else if !self.app_name.is_empty() {
            &self.app_name
        } else {
            "窗口"
        }
    }
}

/// 桌面、任务栏与系统外壳窗口的窗口类名：不作为窗口截图候选，否则点击桌面空白处会命中整屏窗口。
const EXCLUDED_WINDOW_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Shell_InputSwitchTopLevelWindow",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "ForegroundStaging",
    "MultitaskingViewFrame",
    "DV2ControlHost",
    "MsgrIMEWindowClass",
    "TaskListThumbnailWnd",
    "SysShadow",
];

/// 判断窗口类名是否属于应排除的系统外壳/桌面窗口（忽略 ASCII 大小写）。
pub fn is_excluded_window_class(class_name: &str) -> bool {
    EXCLUDED_WINDOW_CLASSES
        .iter()
        .any(|excluded| excluded.eq_ignore_ascii_case(class_name))
}

/// 把窗口边界裁剪到冻结帧范围内，返回冻结帧局部物理像素选区；无交集返回 `None`。
pub fn window_region(
    frame_origin: (i32, i32),
    frame_size: (u32, u32),
    window: &WindowInfo,
) -> Option<Region> {
    if frame_size.0 == 0 || frame_size.1 == 0 || window.width == 0 || window.height == 0 {
        return None;
    }

    let frame_left = i64::from(frame_origin.0);
    let frame_top = i64::from(frame_origin.1);
    let frame_right = frame_left + i64::from(frame_size.0);
    let frame_bottom = frame_top + i64::from(frame_size.1);

    let win_left = i64::from(window.x);
    let win_top = i64::from(window.y);
    let win_right = win_left + i64::from(window.width);
    let win_bottom = win_top + i64::from(window.height);

    let left = win_left.max(frame_left);
    let top = win_top.max(frame_top);
    let right = win_right.min(frame_right);
    let bottom = win_bottom.min(frame_bottom);
    if right <= left || bottom <= top {
        return None;
    }

    Some(Region {
        x: (left - frame_left) as i32,
        y: (top - frame_top) as i32,
        width: (right - left) as u32,
        height: (bottom - top) as u32,
    })
}

/// 按从最上层到最下层的顺序返回第一个包含屏幕物理点 `(x, y)` 的窗口索引。
pub fn hit_test(windows: &[WindowInfo], x: i32, y: i32) -> Option<usize> {
    let px = i64::from(x);
    let py = i64::from(y);
    windows.iter().position(|window| {
        if window.width == 0 || window.height == 0 {
            return false;
        }
        let left = i64::from(window.x);
        let top = i64::from(window.y);
        let right = left + i64::from(window.width);
        let bottom = top + i64::from(window.height);
        left <= px && px < right && top <= py && py < bottom
    })
}

/// 把遮罩逻辑像素指针换算为屏幕物理点后做命中测试；换算规则复用 `region::logical_to_physical`。
pub fn hit_test_logical(
    windows: &[WindowInfo],
    frame_origin: (i32, i32),
    logical_point: (f32, f32),
    scale_factor: f32,
) -> Option<usize> {
    let screen_x = frame_origin.0 + logical_to_physical(logical_point.0, scale_factor);
    let screen_y = frame_origin.1 + logical_to_physical(logical_point.1, scale_factor);
    hit_test(windows, screen_x, screen_y)
}
