// 单次遮罩会话的状态所有者；不持有 Slint 视图，回调只通过 Weak 升级使用视图。
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use litecapper::app::annotation_controls::StrokeBuffer;
use litecapper::app::capture_flow;
use litecapper::app::capture_workspace::{RegionDraft, ToolbarDrag};
use litecapper::capture::Frame;
use litecapper::export::LatestFrame;
use litecapper::settings::Settings;

use crate::{MainWindow, RegionOverlay};

use super::picker::PickerUiState;
use super::{annotation, picker, selection};
use crate::shell::annotation::preview::DraftPreviewJob;

pub(super) struct OverlayRuntime {
    pub(super) weak_app: slint::Weak<MainWindow>,
    pub(super) latest: LatestFrame,
    pub(super) draft: Arc<Mutex<Option<RegionDraft>>>,
    pub(super) preview_queue: Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
    pub(super) output_gate: Arc<capture_flow::OutputGate>,
    pub(super) settings: Arc<Mutex<Settings>>,
    pub(super) frozen_source: Arc<Mutex<Option<Arc<Frame>>>>,
    pub(super) allow_picker: bool,
    pub(super) picker_state: Arc<Mutex<PickerUiState>>,
    pub(super) freehand_points: Rc<RefCell<StrokeBuffer>>,
    pub(super) toolbar_drag: Rc<Cell<Option<ToolbarDrag>>>,
}

impl OverlayRuntime {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        weak_app: slint::Weak<MainWindow>,
        latest: LatestFrame,
        draft: Arc<Mutex<Option<RegionDraft>>>,
        preview_queue: Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
        output_gate: Arc<capture_flow::OutputGate>,
        settings: Arc<Mutex<Settings>>,
        frozen_source: Arc<Mutex<Option<Arc<Frame>>>>,
        allow_picker: bool,
    ) -> Rc<Self> {
        Rc::new(Self {
            weak_app,
            latest,
            draft,
            preview_queue,
            output_gate,
            settings,
            frozen_source,
            allow_picker,
            picker_state: Arc::new(Mutex::new(PickerUiState::default())),
            freehand_points: Rc::new(RefCell::new(StrokeBuffer::default())),
            toolbar_drag: Rc::new(Cell::new(None)),
        })
    }

    pub(super) fn bind(self: &Rc<Self>, overlay: &Rc<RegionOverlay>) {
        selection::wire(overlay, self);
        picker::wire(overlay, self);
        annotation::wire(overlay, self);
    }
}

#[cfg(test)]
pub(crate) mod tests;
