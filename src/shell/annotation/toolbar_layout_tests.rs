//! 共享标注工具栏的实际渲染几何：宽版与紧凑版的两行竖分隔线都应垂直居中。
use slint::{ComponentHandle, LogicalSize};

const DIVIDER: (u8, u8, u8) = (0x3b, 0x42, 0x50);
const SELECTED: (u8, u8, u8) = (0x25, 0x63, 0xeb);

fn init_render_backend() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .expect("初始化无窗口渲染后端");
}

fn assert_toolbar_dividers_are_centered(viewport_width: f32) {
    let editor = crate::AnnotationEditor::new().expect("创建标注窗口");
    editor.set_palette(super::palette_model());
    editor.show().expect("无窗口后端可展示标注窗口");
    editor
        .window()
        .set_size(LogicalSize::new(viewport_width, 720.0));
    let snapshot = editor.window().take_snapshot().expect("渲染标注窗口");
    let width = snapshot.width() as usize;
    let height = snapshot.height() as usize;
    let pixel = |x: usize, y: usize| {
        let p = snapshot.as_slice()[y * width + x];
        (p.r, p.g, p.b)
    };

    // 选中工具和主按钮共用强调蓝，默认色板不产生同色像素；按行聚合得到两行控件的中线。
    let mut selected_rows = vec![false; height];
    for (y, selected) in selected_rows.iter_mut().enumerate() {
        *selected = (0..width).any(|x| pixel(x, y) == SELECTED);
    }
    let selected_bands: Vec<(usize, usize)> =
        selected_rows
            .iter()
            .enumerate()
            .fold(Vec::new(), |mut bands, (y, &selected)| {
                if !selected {
                    return bands;
                }
                match bands.last_mut() {
                    Some((_, end)) if *end == y => *end = y + 1,
                    _ => bands.push((y, y + 1)),
                }
                bands
            });
    assert_eq!(
        selected_bands.len(),
        2,
        "宽 {viewport_width}：主栏与样式栏各有一组选中控件"
    );
    let row_center = |(start, end): (usize, usize)| (start + end) as f32 / 2.0;
    let main_center = row_center(selected_bands[0]);
    let style_center = row_center(selected_bands[1]);
    assert_eq!(main_center, 26.0, "宽 {viewport_width}：主栏控件中线");
    assert_eq!(style_center, 71.0, "宽 {viewport_width}：样式栏控件中线");

    let mut divider_runs = Vec::new();
    for x in 0..width {
        let mut y = 0;
        while y < height {
            if pixel(x, y) != DIVIDER {
                y += 1;
                continue;
            }
            let start = y;
            while y < height && pixel(x, y) == DIVIDER {
                y += 1;
            }
            if y - start >= 10 {
                divider_runs.push((x, start, y));
            }
        }
    }
    let (main_dividers, style_dividers): (Vec<_>, Vec<_>) = divider_runs
        .iter()
        .partition(|(_, start, end)| end - start == 22);
    assert_eq!(
        main_dividers.len(),
        4,
        "宽 {viewport_width}：主栏分隔线数量与高度"
    );
    assert_eq!(
        style_dividers.len(),
        1,
        "宽 {viewport_width}：样式栏分隔线数量与高度"
    );
    for (_, start, end) in main_dividers {
        assert_eq!(
            row_center((start, end)),
            main_center,
            "宽 {viewport_width}：主栏分隔线与图标按钮同中线"
        );
    }
    for (_, start, end) in style_dividers {
        assert_eq!(
            row_center((start, end)),
            style_center,
            "宽 {viewport_width}：样式栏分隔线与分段控件同中线"
        );
        assert_eq!(end - start, 18, "样式栏分隔线保留原高度");
    }
}

#[test]
fn toolbar_dividers_are_centered_on_their_rows() {
    init_render_backend();
    for viewport_width in [880.0, 780.0] {
        assert_toolbar_dividers_are_centered(viewport_width);
    }
}

// 描边工具的宽度值按钮与线头控件全部落在工具栏内，不在 780px 紧凑宽度被裁掉。
fn assert_style_row_fits(viewport_width: f32, active_tool: i32, arrow_style_index: i32) {
    let editor = crate::AnnotationEditor::new().expect("创建标注窗口");
    editor.set_palette(super::palette_model());
    editor.set_active_tool(active_tool);
    editor.set_arrow_style_index(arrow_style_index);
    editor.set_stroke_width_value(12);
    editor.show().expect("无窗口后端可展示标注窗口");
    editor
        .window()
        .set_size(LogicalSize::new(viewport_width, 720.0));
    let snapshot = editor.window().take_snapshot().expect("渲染标注窗口");
    let width = snapshot.width() as usize;
    let pixel = |x: usize, y: usize| {
        let p = snapshot.as_slice()[y * width + x];
        (p.r, p.g, p.b)
    };
    // 第二行背景 #1c1f26，居中区域 y≈52..90 内所有非背景像素都必须留出右边距。
    let bg = (0x1c, 0x1f, 0x26);
    let mut rightmost = 0usize;
    let mut found = false;
    for y in 52..90 {
        for x in 0..width {
            if pixel(x, y) != bg {
                rightmost = rightmost.max(x);
                found = true;
            }
        }
    }
    assert!(
        found,
        "宽 {viewport_width} 工具 {active_tool}：第二行应有可见控件"
    );
    assert!(
        rightmost + 2 < width,
        "宽 {viewport_width} 工具 {active_tool} 线头 {arrow_style_index}：第二行最右像素 {rightmost} 越界（宽 {width}）"
    );
}

#[test]
fn stroke_width_control_and_arrow_choices_fit_compact_toolbar() {
    init_render_backend();
    for viewport_width in [880.0, 780.0] {
        for active_tool in [0, 1, 8, 9, 10] {
            assert_style_row_fits(viewport_width, active_tool, 4);
        }
    }
}

#[test]
fn editor_compact_mode_follows_width_events_across_880_boundary() {
    init_render_backend();
    let editor = crate::AnnotationEditor::new().expect("创建标注窗口");
    editor.set_palette(super::palette_model());
    editor.show().expect("无窗口后端可展示标注窗口");
    for (viewport_width, expected) in [
        (1040.0, false),
        (880.0, false),
        (879.0, true),
        (780.0, true),
        (1000.0, false),
    ] {
        editor
            .window()
            .set_size(LogicalSize::new(viewport_width, 720.0));
        let _ = editor.window().take_snapshot().expect("渲染标注窗口");
        assert_eq!(
            editor.get_compact(),
            expected,
            "宽 {viewport_width}：紧凑模式应为 {expected}"
        );
    }
}
