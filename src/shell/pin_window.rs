// 贴图窗口：PinManager 管状态，本模块管 Slint 窗口与回调。
use std::cell::RefCell;
use std::sync::Arc;

use slint::ComponentHandle;

use litecapper::app::pin_flow::{PinError, PinId, PinManager};
use litecapper::capture::Frame;
use litecapper::pin::initial_window_position;
use litecapper::platform;

use crate::PinWindow;
use crate::shell::annotation::frame_to_image;

struct PinWindowEntry {
    id: PinId,
    _window: PinWindow,
}

#[derive(Default)]
struct PinRegistry {
    manager: PinManager,
    windows: Vec<PinWindowEntry>,
}

thread_local! {
    /// 当前所有贴图窗口与缩放状态（仅 UI 线程访问）；关闭后从列表移除并释放窗口。
    static PIN_REGISTRY: RefCell<PinRegistry> = RefCell::new(PinRegistry::default());
}

/// 在 UI 线程按来源帧创建一张贴图窗口并登记；多张贴图各自独立。
pub(super) fn open_pin_window(frame: Arc<Frame>) -> Result<PinId, String> {
    let (record, cascade_index) = PIN_REGISTRY
        .with(|registry| {
            let mut registry = registry.borrow_mut();
            let cascade_index = registry.windows.len();
            let record = registry.manager.add_shared(frame)?;
            Ok::<_, PinError>((record, cascade_index))
        })
        .map_err(|err| err.to_string())?;
    let id = record.id();
    let initial_size = record.view().window_size();
    let pin = match PinWindow::new() {
        Ok(pin) => pin,
        Err(err) => {
            PIN_REGISTRY.with(|registry| {
                registry.borrow_mut().manager.remove(id);
            });
            return Err(format!("创建贴图窗口失败：{err}"));
        }
    };
    pin.set_pin_image(frame_to_image(record.frame()));
    let initial_width = (initial_size.0.round() as u32).max(1);
    let initial_height = (initial_size.1.round() as u32).max(1);
    pin.window()
        .set_size(slint::PhysicalSize::new(initial_width, initial_height));
    let work_area = platform::primary_work_area().unwrap_or((
        0,
        0,
        record.frame().width,
        record.frame().height,
    ));
    let anchor = (record.frame().origin_x, record.frame().origin_y);
    let (x, y) = initial_window_position(
        work_area,
        (initial_width, initial_height),
        cascade_index,
        anchor,
    );
    pin.window()
        .set_position(slint::PhysicalPosition::new(x, y));

    let weak_window = pin.as_weak();
    pin.on_close_requested(move || {
        let Some(window) = weak_window.upgrade() else {
            return;
        };
        let _ = window.hide();
        PIN_REGISTRY.with(|registry| {
            let mut registry = registry.borrow_mut();
            registry.manager.remove(id);
            registry.windows.retain(|entry| entry.id != id);
        });
    });

    let weak_window = pin.as_weak();
    pin.on_zoom_requested(move |delta_y| {
        let Some(window) = weak_window.upgrade() else {
            return;
        };
        let size =
            PIN_REGISTRY.with(|registry| registry.borrow_mut().manager.apply_wheel(id, delta_y));
        if let Some((width, height)) = size {
            // 只调整窗口尺寸、保持左上角固定，避免同时移动窗口与改尺寸造成抖动。
            window.window().set_size(slint::PhysicalSize::new(
                width.round().max(1.0) as u32,
                height.round().max(1.0) as u32,
            ));
        }
    });

    // 新窗口映射前先装好首帧闸门，绘制完成前不把黑底贴图表面暴露给合成器。
    crate::shell::first_frame::install_cloak_until_painted(pin.as_weak());
    if let Err(err) = pin.show() {
        PIN_REGISTRY.with(|registry| {
            registry.borrow_mut().manager.remove(id);
        });
        return Err(format!("显示贴图窗口失败：{err}"));
    }
    PIN_REGISTRY.with(|registry| {
        registry
            .borrow_mut()
            .windows
            .push(PinWindowEntry { id, _window: pin });
    });
    Ok(id)
}
