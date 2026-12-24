// 区域标注渲染：矢量快路径与整帧渲染后裁剪逐像素一致，破坏性效果保持整帧回退。

use litecapper::annotate::{self, Annotation, AnnotationStyle, ArrowStyle, Point};
use litecapper::capture::Frame;
use litecapper::region::Region;

fn patterned_frame(width: u32, height: u32, opaque: bool) -> Frame {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let checker = if (x / 7 + y / 5) % 2 == 0 { 24 } else { 0 };
            let alpha = if opaque {
                255
            } else {
                [48, 112, 176, 224, 255][((x / 3 + y * 2) % 5) as usize]
            };
            rgba.extend_from_slice(&[
                (x * 11 + y * 3 + checker).min(255) as u8,
                (y * 13 + x * 2 + checker).min(255) as u8,
                ((x * y) % 211 + checker).min(255) as u8,
                alpha,
            ]);
        }
    }
    Frame {
        width,
        height,
        rgba,
        origin_x: -1920,
        origin_y: 37,
        scale_factor: 1.25,
    }
}

/// 旧行为独立 oracle：整帧按绝对坐标渲染，再裁出目标区域。
fn whole_frame_oracle(frozen: &Frame, region: Region, annotations: &[Annotation]) -> Frame {
    let absolute: Vec<Annotation> = annotations
        .iter()
        .map(|annotation| annotation.translated(region.x, region.y))
        .collect();
    annotate::render(frozen, &absolute)
        .expect("整帧 oracle 应可渲染")
        .crop(&region)
        .expect("oracle 应可裁剪")
}

fn assert_same_frame(actual: &Frame, expected: &Frame) {
    assert_eq!(actual.width, expected.width, "宽度");
    assert_eq!(actual.height, expected.height, "高度");
    assert_eq!(actual.origin_x, expected.origin_x, "原点 X");
    assert_eq!(actual.origin_y, expected.origin_y, "原点 Y");
    assert_eq!(actual.scale_factor, expected.scale_factor, "缩放因子");
    assert_eq!(actual.rgba.len(), expected.rgba.len(), "像素缓冲长度");
    if actual.rgba != expected.rgba {
        let diffs: Vec<(u32, u32)> = actual
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.rgba.as_chunks::<4>().0.iter())
            .enumerate()
            .filter(|(_, (left, right))| left != right)
            .map(|(pixel, _)| (pixel as u32 % actual.width, pixel as u32 / actual.width))
            .collect();
        let index = actual
            .rgba
            .iter()
            .zip(&expected.rgba)
            .position(|(left, right)| left != right)
            .expect("不等时必有首个差异");
        let pixel = index / 4;
        let x = pixel as u32 % actual.width;
        let y = pixel as u32 / actual.width;
        panic!(
            "局部渲染与整帧裁剪不一致：{} 个差异像素，范围 ({},{})..({},{})；首个像素 ({x}, {y})，实际 {:?}，期望 {:?}",
            diffs.len(),
            diffs.iter().map(|p| p.0).min().unwrap_or(0),
            diffs.iter().map(|p| p.1).min().unwrap_or(0),
            diffs.iter().map(|p| p.0).max().unwrap_or(0),
            diffs.iter().map(|p| p.1).max().unwrap_or(0),
            &actual.rgba[pixel * 4..pixel * 4 + 4],
            &expected.rgba[pixel * 4..pixel * 4 + 4]
        );
    }
}

fn region(x: i32, y: i32, width: u32, height: u32) -> Region {
    Region {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn each_vector_annotation_matches_whole_frame_oracle_inside_small_region() {
    let frozen = patterned_frame(180, 130, true);
    let region = region(23, 17, 112, 80);
    let style = AnnotationStyle::default();
    let rect = Annotation::rect_from_drag_with_style(
        Point { x: 3.0, y: 4.0 },
        Point { x: 62.0, y: 39.0 },
        style,
    )
    .unwrap();
    let ellipse = Annotation::ellipse_from_drag_with_style(
        Point { x: 42.0, y: 18.0 },
        Point { x: 118.0, y: 63.0 },
        style,
    )
    .unwrap();
    let line = Annotation::line_from_drag_with_style(
        Point { x: -6.0, y: 71.0 },
        Point { x: 104.0, y: 8.0 },
        style,
    )
    .unwrap();
    let stroke = Annotation::freehand_from_points_with_style(
        &[
            Point { x: -4.0, y: 22.0 },
            Point { x: 8.0, y: 18.0 },
            Point { x: 24.0, y: 29.0 },
            Point { x: 41.0, y: 24.0 },
            Point { x: 68.0, y: 55.0 },
            Point { x: 95.0, y: 48.0 },
            Point { x: 124.0, y: 76.0 },
        ],
        style,
    )
    .unwrap();
    let text = Annotation::text_at_with_style(Point { x: 11.0, y: 49.0 }, "区域Ab", style).unwrap();
    let number = Annotation::number_at_with_style(Point { x: 93.0, y: 24.0 }, 12, style);

    for (name, annotation) in [
        ("矩形", rect),
        ("椭圆", ellipse),
        ("直线", line),
        ("自由画笔", stroke),
        ("文字", text),
        ("序号", number),
    ] {
        let annotations = [annotation];
        let actual = annotate::render_in_region(&frozen, region, &annotations).unwrap();
        let expected = whole_frame_oracle(&frozen, region, &annotations);
        assert_same_frame(&actual, &expected);
        assert_eq!(actual.rgba, expected.rgba, "{name} 应与整帧裁剪逐像素一致");
    }
}

#[test]
fn every_arrow_style_and_mixed_vector_order_match_whole_frame_oracle() {
    let frozen = patterned_frame(170, 120, true);
    let region = region(19, 13, 118, 78);
    let mut mixed = Vec::new();
    for style in ArrowStyle::ALL {
        let custom = AnnotationStyle {
            arrow_style: style,
            ..AnnotationStyle::default()
        };
        let arrow = Annotation::arrow_from_drag_with_style(
            Point { x: 6.0, y: 12.0 },
            Point { x: 108.0, y: 61.0 },
            custom,
        )
        .unwrap();
        let annotations = [arrow.clone()];
        let actual = annotate::render_in_region(&frozen, region, &annotations).unwrap();
        let expected = whole_frame_oracle(&frozen, region, &annotations);
        assert_same_frame(&actual, &expected);
        assert_eq!(actual.rgba, expected.rgba, "{style:?} 应与整帧裁剪一致");
        mixed.push(arrow);
    }
    mixed.insert(
        1,
        Annotation::rect_from_drag_with_style(
            Point { x: -12.0, y: -8.0 },
            Point { x: 54.0, y: 34.0 },
            AnnotationStyle::default(),
        )
        .unwrap(),
    );
    mixed.push(Annotation::number_at(Point { x: 84.0, y: 40.0 }, 3));
    mixed.push(
        Annotation::ellipse_from_drag(Point { x: 38.0, y: 9.0 }, Point { x: 146.0, y: 96.0 })
            .unwrap(),
    );
    mixed.push(Annotation::text_at(Point { x: 16.0, y: 44.0 }, "叠加").unwrap());

    let actual = annotate::render_in_region(&frozen, region, &mixed).unwrap();
    let expected = whole_frame_oracle(&frozen, region, &mixed);
    assert_same_frame(&actual, &expected);
    assert_eq!(actual.rgba, expected.rgba);
}

#[test]
fn partially_transparent_base_and_one_pixel_region_match_oracle() {
    let frozen = patterned_frame(140, 100, false);
    let annotations = [
        Annotation::line_from_drag(Point { x: -20.0, y: 8.0 }, Point { x: 72.0, y: 51.0 }).unwrap(),
        Annotation::rect_from_drag(Point { x: 5.0, y: 15.0 }, Point { x: 93.0, y: 61.0 }).unwrap(),
    ];
    for region in [
        region(14, 9, 91, 67),
        region(50, 33, 1, 1),
        region(0, 0, 140, 100),
    ] {
        let actual = annotate::render_in_region(&frozen, region, &annotations).unwrap();
        let expected = whole_frame_oracle(&frozen, region, &annotations);
        assert_same_frame(&actual, &expected);
        assert_eq!(
            actual.rgba, expected.rgba,
            "区域 {region:?} 应与整帧结果一致"
        );
    }

    // 半透明底图即使描边完全在选区内也保留整帧路径，避免单像素覆盖舍入差异。
    let local = region(5, 4, 90, 64);
    let cases = [
        (
            "直线",
            Annotation::line_from_drag(Point { x: 8.0, y: 10.0 }, Point { x: 72.0, y: 51.0 })
                .unwrap(),
        ),
        (
            "椭圆",
            Annotation::ellipse_from_drag(Point { x: 12.0, y: 8.0 }, Point { x: 78.0, y: 54.0 })
                .unwrap(),
        ),
        (
            "文字",
            Annotation::text_at(Point { x: 20.0, y: 20.0 }, "半透明底").unwrap(),
        ),
    ];
    for (name, annotation) in cases {
        let annotations = [annotation];
        let actual = annotate::render_in_region(&frozen, local, &annotations).unwrap();
        let expected = whole_frame_oracle(&frozen, local, &annotations);
        assert_same_frame(&actual, &expected);
        assert_eq!(actual.rgba, expected.rgba, "{name} 应与整帧结果一致");
    }
}

#[test]
fn fully_contained_mixed_vectors_match_whole_frame_oracle_on_opaque_base() {
    let frozen = patterned_frame(180, 130, true);
    let region = region(24, 18, 126, 92);
    let annotations = [
        Annotation::rect_from_drag(Point { x: 5.0, y: 5.0 }, Point { x: 55.0, y: 34.0 }).unwrap(),
        Annotation::ellipse_from_drag(Point { x: 45.0, y: 18.0 }, Point { x: 112.0, y: 72.0 })
            .unwrap(),
        Annotation::line_from_drag(Point { x: 4.0, y: 80.0 }, Point { x: 91.0, y: 12.0 }).unwrap(),
        Annotation::arrow_from_drag(Point { x: 15.0, y: 64.0 }, Point { x: 105.0, y: 31.0 })
            .unwrap(),
        Annotation::freehand_from_points(&[
            Point { x: 12.0, y: 13.0 },
            Point { x: 25.0, y: 20.0 },
            Point { x: 43.0, y: 15.0 },
            Point { x: 68.0, y: 42.0 },
        ])
        .unwrap(),
        Annotation::text_at(Point { x: 20.0, y: 48.0 }, "合力Ab").unwrap(),
        Annotation::number_at(Point { x: 75.0, y: 60.0 }, 8),
    ];
    let actual = annotate::render_in_region(&frozen, region, &annotations).unwrap();
    let expected = whole_frame_oracle(&frozen, region, &annotations);
    assert_same_frame(&actual, &expected);
    assert_eq!(actual.rgba, expected.rgba);
}

#[test]
fn destructive_effects_and_mixed_lists_keep_whole_frame_oracle_result() {
    let frozen = patterned_frame(180, 130, true);
    let region = region(21, 15, 113, 82);
    let mosaic =
        Annotation::mosaic_from_drag(Point { x: 27.0, y: 13.0 }, Point { x: 86.0, y: 58.0 })
            .expect("有效马赛克");
    let blur = Annotation::blur_from_drag(Point { x: 4.0, y: 28.0 }, Point { x: 64.0, y: 70.0 })
        .expect("有效模糊");
    let spotlight =
        Annotation::spotlight_from_drag(Point { x: 55.0, y: 22.0 }, Point { x: 127.0, y: 83.0 })
            .expect("有效聚光灯");
    let rect =
        Annotation::rect_from_drag(Point { x: 8.0, y: 6.0 }, Point { x: 104.0, y: 72.0 }).unwrap();
    let text = Annotation::text_at(Point { x: 14.0, y: 37.0 }, "效果后文字").unwrap();
    for annotations in [
        vec![mosaic.clone()],
        vec![blur.clone()],
        vec![spotlight.clone()],
        vec![rect.clone(), mosaic, text.clone()],
        vec![blur, text.clone(), spotlight, rect],
    ] {
        let actual = annotate::render_in_region(&frozen, region, &annotations).unwrap();
        let expected = whole_frame_oracle(&frozen, region, &annotations);
        assert_same_frame(&actual, &expected);
        assert_eq!(actual.rgba, expected.rgba);
    }
}

#[test]
fn invalid_frozen_frame_is_rejected_for_vector_fast_path_and_effects() {
    let mut broken = patterned_frame(40, 30, true);
    broken.rgba.pop();
    let small = region(2, 3, 20, 17);
    let vector =
        Annotation::rect_from_drag(Point { x: 1.0, y: 1.0 }, Point { x: 12.0, y: 9.0 }).unwrap();
    let effect =
        Annotation::mosaic_from_drag(Point { x: 1.0, y: 1.0 }, Point { x: 12.0, y: 9.0 }).unwrap();
    for annotation in [vector, effect] {
        assert_eq!(
            annotate::render_in_region(&broken, small, &[annotation]),
            Err(annotate::AnnotateError::InvalidFrame)
        );
    }
}
