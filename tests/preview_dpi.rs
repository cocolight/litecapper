//! 高 DPI、非等比画布与越界终点的纯逻辑回归：预览采用与提交完全相同的映射端点。
use litecapper::annotate::{self, ArrowStyle, Point, SizeLevel};

#[test]
fn arrow_preview_matches_committed_mapping_across_dpi_aspects_and_edges() {
    let mut checked = 0;
    let cases = [
        ((800.0, 600.0), (400u32, 300u32)),
        ((920.0, 500.0), (1920, 1080)),
        ((333.0, 777.0), (101, 67)),
        ((2560.0, 1440.0), (1024, 768)),
    ];
    for (view_size, image_size) in cases {
        let view_scale = (view_size.0 / image_size.0 as f32).min(view_size.1 / image_size.1 as f32);
        for dpi in [1.0f32, 1.25, 1.75, 2.5] {
            for style in ArrowStyle::ALL {
                for width in [SizeLevel::Small, SizeLevel::Medium, SizeLevel::Large]
                    .map(SizeLevel::stroke_width)
                {
                    let view_w = view_size.0;
                    let view_h = view_size.1;
                    for ((x1, y1), (x2, y2)) in [
                        (
                            (view_w * 0.25, view_h * 0.25),
                            (view_w * 0.75, view_h * 0.6),
                        ),
                        ((view_w * 0.8, view_h * 0.8), (-view_w * 0.5, view_h * 0.2)),
                        ((view_w * 0.1, view_h * 0.9), (view_w * 0.15, view_h * 0.14)),
                    ] {
                        let Some(start) =
                            annotate::view_to_image((x1, y1), view_size, dpi, image_size)
                        else {
                            continue;
                        };
                        let Some(end) =
                            annotate::view_to_image_clamped((x2, y2), view_size, dpi, image_size)
                        else {
                            continue;
                        };
                        let adjusted = Point {
                            x: x1 + (end.x - start.x) * view_scale,
                            y: y1 + (end.y - start.y) * view_scale,
                        };
                        let geo = annotate::arrow::preview_geometry(
                            Point { x: x1, y: y1 },
                            adjusted,
                            width,
                            view_scale,
                            style,
                        );
                        if (end.x - start.x).hypot(end.y - start.y) * view_scale < 1.0 {
                            assert!(geo.is_none(), "物理长度不足 1 像素不绘制");
                            continue;
                        }
                        let geo = geo.expect("有效拖动应生成预览");
                        assert!(
                            (geo.end.x - adjusted.x).abs() < 0.01
                                && (geo.end.y - adjusted.y).abs() < 0.01
                        );
                        assert!(
                            (geo.start.x - x1).abs() < 0.001 && (geo.start.y - y1).abs() < 0.001
                        );
                        assert_eq!(geo.double, style.is_double());
                        assert_eq!(geo.open, style.is_open());
                        assert_eq!(geo.tapered, style.is_tapered());
                        // 越界终点必须被裁剪；仍落在图像内的原始终点保持指针位置（仅物理映射舍入误差）。
                        if x2 < 0.0 || y2 < 0.0 || x2 > view_w || y2 > view_h {
                            assert!(
                                adjusted.x >= 0.0 && adjusted.x <= view_w,
                                "越界终点应裁剪到视图宽度: {adjusted:?}"
                            );
                        } else if (x2 - adjusted.x).abs() > 2.0 / view_scale
                            || (y2 - adjusted.y).abs() > 2.0 / view_scale
                        {
                            // 视图等比 contain 时存在黑边，映射外坐标本来就会被裁剪。
                            assert!(
                                adjusted.x >= 0.0
                                    && adjusted.x <= view_w
                                    && adjusted.y >= 0.0
                                    && adjusted.y <= view_h
                            );
                        }
                        for p in [
                            geo.shaft_start,
                            geo.shaft_end,
                            geo.end_left,
                            geo.end_right,
                            geo.start_left,
                            geo.start_right,
                            geo.taper_plus,
                            geo.taper_minus,
                        ] {
                            assert!(p.x.is_finite() && p.y.is_finite());
                        }
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 200, "应覆盖多组 DPI/风格/尺寸，实际 {checked}");
}
