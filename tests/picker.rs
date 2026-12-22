use litecapper::capture::Frame;
use litecapper::picker::*;

fn frame(width: u32, height: u32) -> Frame {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[
                (x * 17 + 3) as u8,
                (y * 29 + 7) as u8,
                (x * 3 + y * 5) as u8,
                255,
            ]);
        }
    }
    Frame {
        width,
        height,
        rgba,
        origin_x: 100,
        origin_y: 200,
        scale_factor: 1.0,
    }
}

#[test]
fn samples_original_pixel_and_reports_full_screen_coordinate() {
    let f = frame(20, 16);
    let s = sample_pixel(&f, 3, 2).expect("真实像素");
    assert_eq!((s.x, s.y), (103, 202));
    assert_eq!(
        s.color,
        Rgba8 {
            r: 54,
            g: 65,
            b: 19,
            a: 255
        }
    );
    assert!(sample_pixel(&f, 20, 2).is_none());
    assert!(sample_pixel(&f, 2, 16).is_none());
}

#[test]
fn formats_decimal_and_uppercase_hex_from_same_rgb() {
    let white = Rgba8 {
        r: 255,
        g: 255,
        b: 255,
        a: 128,
    };
    assert_eq!(format_rgb(white), "255, 255, 255");
    assert_eq!(format_hex(white), "#FFFFFF");
    let dark = Rgba8 {
        r: 0,
        g: 10,
        b: 255,
        a: 0,
    };
    assert_eq!(format_rgb(dark), "0, 10, 255");
    assert_eq!(format_hex(dark), "#000AFF");
    assert_eq!(ColorFormat::Hex.format(dark), "#000AFF");
    assert_eq!(ColorFormat::Rgb.format(white), "255, 255, 255");
}

#[test]
fn shift_style_format_toggle_is_a_latching_switch_not_a_hold() {
    let mut format = ColorFormat::Rgb;
    format = format.toggled();
    assert_eq!(format, ColorFormat::Hex, "按一下进入十六进制，松开不恢复");
    format = format.toggled();
    assert_eq!(format, ColorFormat::Rgb, "再按一下回到十进制");
    let white = Rgba8 {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    assert_eq!(ColorFormat::Rgb.toggled().format(white), "#FFFFFF");
    assert_eq!(ColorFormat::Hex.toggled().format(white), "255, 255, 255");
}

#[test]
fn magnifies_nine_by_nine_with_nearest_neighbor_blocks() {
    let f = frame(20, 20);
    let bmp = magnify(&f, (8, 9), 2).expect("中心在帧内");
    assert_eq!((bmp.width, bmp.height), (18, 18));
    for gy in 0..9usize {
        for gx in 0..9usize {
            let sx = 8 + gx - 4;
            let sy = 9 + gy - 4;
            let src = f.rgba[(sy * 20 + sx) * 4..(sy * 20 + sx) * 4 + 4].to_vec();
            for yy in 0..2usize {
                for xx in 0..2usize {
                    let px = gx * 2 + xx;
                    let py = gy * 2 + yy;
                    let i = (py * 18 + px) * 4;
                    assert_eq!(
                        &bmp.rgba[i..i + 4],
                        src.as_slice(),
                        "cell {gx},{gy} 内部必须同色"
                    );
                }
            }
        }
    }
}

#[test]
fn frame_edges_keep_center_and_leave_out_of_frame_cells_transparent() {
    let f = frame(20, 20);
    let bmp = magnify(&f, (0, 0), 1).expect("左上角真实像素");
    for gy in 0..9usize {
        for gx in 0..9usize {
            let i = (gy * 9 + gx) * 4;
            if gx < 4 || gy < 4 {
                assert_eq!(&bmp.rgba[i..i + 4], &[0, 0, 0, 0], "越界格透明");
            } else {
                let sx = gx - 4;
                let sy = gy - 4;
                let src = &f.rgba[(sy * 20 + sx) * 4..(sy * 20 + sx) * 4 + 4];
                assert_eq!(&bmp.rgba[i..i + 4], src);
            }
        }
    }
    assert!(magnify(&f, (20, 0), 1).is_none());
}

#[test]
fn device_cell_size_keeps_grid_near_120_logical_pixels() {
    let cases: [(f32, u32, f32); 5] = [
        (1.0, 13, 117.0),
        (1.25, 17, 122.4),
        (1.5, 20, 120.0),
        (1.75, 23, 207.0 / 1.75),
        (2.0, 27, 121.5),
    ];
    for (scale, expected_cell, expected_logical) in cases {
        assert_eq!(magnifier_cell_px(scale), expected_cell);
        let logical = magnifier_grid_logical(scale);
        assert!(
            (logical - expected_logical).abs() < 0.001,
            "{scale}: {logical}"
        );
        assert!((117.0..=123.0).contains(&logical));
    }
}

fn r(x: f32, y: f32, width: f32, height: f32) -> LogicalRect {
    LogicalRect {
        x,
        y,
        width,
        height,
    }
}

fn place(
    pointer: (f32, f32),
    viewport: (f32, f32),
    widget: (f32, f32),
    toolbar: Option<LogicalRect>,
    selection: Option<LogicalRect>,
    previous: Option<MagnifierSide>,
) -> Option<MagnifierPlacement> {
    place_magnifier(pointer, viewport, widget, toolbar, selection, previous)
}

#[test]
fn magnifier_defaults_below_right_and_flips_at_screen_edges() {
    let widget = (122.0, 180.0);
    let vp = (1920.0, 1080.0);
    assert_eq!(
        place((500.0, 400.0), vp, widget, None, None, None).map(|p| (p.x, p.y, p.side)),
        Some((520.0, 420.0, MagnifierSide::BottomRight))
    );
    assert_eq!(
        place((1900.0, 400.0), vp, widget, None, None, None).map(|p| (p.x, p.y, p.side)),
        Some((1758.0, 420.0, MagnifierSide::BottomLeft))
    );
    assert_eq!(
        place((500.0, 1070.0), vp, widget, None, None, None).map(|p| (p.x, p.y, p.side)),
        Some((520.0, 870.0, MagnifierSide::TopRight))
    );
    assert_eq!(
        place((1900.0, 1070.0), vp, widget, None, None, None).map(|p| (p.x, p.y, p.side)),
        Some((1758.0, 870.0, MagnifierSide::TopLeft))
    );
    for pointer in [
        (500.0, 400.0),
        (1900.0, 400.0),
        (500.0, 1070.0),
        (1900.0, 1070.0),
    ] {
        let p = place(pointer, vp, widget, None, None, None).unwrap();
        assert!(p.x >= 8.0 && p.y >= 8.0 && p.x + 122.0 <= 1912.0 && p.y + 180.0 <= 1072.0);
    }
}

#[test]
fn magnifier_switches_side_of_toolbar_and_is_never_drawn_over_it() {
    let widget = (122.0, 180.0);
    let toolbar = r(400.0, 430.0, 760.0, 90.0);
    let placed = place(
        (500.0, 400.0),
        (1920.0, 1080.0),
        widget,
        Some(toolbar),
        None,
        None,
    )
    .expect("工具栏上方有空间");
    assert_eq!(
        (placed.x, placed.y, placed.side),
        (520.0, 200.0, MagnifierSide::TopRight)
    );
    assert!(!r(placed.x, placed.y, widget.0, widget.1).overlaps(&toolbar));
    assert_eq!(
        place(
            (500.0, 400.0),
            (1920.0, 1080.0),
            widget,
            Some(r(0.0, 0.0, 1920.0, 1080.0)),
            None,
            None
        ),
        None
    );
}

#[test]
fn magnifier_prefers_clearing_selection_when_new_but_stays_visible_when_selection_fills_screen() {
    let widget = (122.0, 180.0);
    let selection = r(510.0, 410.0, 300.0, 300.0);
    let initial = place(
        (500.0, 400.0),
        (1920.0, 1080.0),
        widget,
        None,
        Some(selection),
        None,
    )
    .unwrap();
    assert_eq!(
        (initial.x, initial.y, initial.side),
        (358.0, 420.0, MagnifierSide::BottomLeft)
    );
    let full = r(0.0, 0.0, 1920.0, 1080.0);
    let initial = place(
        (500.0, 400.0),
        (1920.0, 1080.0),
        widget,
        None,
        Some(full),
        None,
    )
    .unwrap();
    assert_eq!(
        (initial.x, initial.y, initial.side),
        (520.0, 420.0, MagnifierSide::BottomRight)
    );
}

#[test]
fn chosen_direction_sticks_during_continuous_movement_even_if_another_clears_selection() {
    let widget = (122.0, 180.0);
    let vp = (1920.0, 1080.0);
    let selection = r(510.0, 410.0, 300.0, 300.0);
    let mut previous = Some(MagnifierSide::BottomRight);
    let mut last = None;
    for pointer in [
        (500.0, 400.0),
        (510.0, 420.0),
        (550.0, 470.0),
        (650.0, 520.0),
        (700.0, 500.0),
    ] {
        let placed = place(pointer, vp, widget, None, Some(selection), previous).unwrap();
        assert_eq!(placed.side, MagnifierSide::BottomRight);
        assert_eq!((placed.x, placed.y), (pointer.0 + 20.0, pointer.1 + 20.0));
        assert_ne!(last, Some((placed.x, placed.y)));
        last = Some((placed.x, placed.y));
        previous = Some(placed.side);
    }
}

#[test]
fn edge_switch_has_hysteresis_and_does_not_flip_back_while_current_side_is_valid() {
    let widget = (122.0, 180.0);
    let vp = (1920.0, 1080.0);
    let at_right = place(
        (1900.0, 400.0),
        vp,
        widget,
        None,
        None,
        Some(MagnifierSide::BottomRight),
    )
    .unwrap();
    assert_eq!(
        (at_right.x, at_right.side),
        (1758.0, MagnifierSide::BottomLeft)
    );
    let moved_back = place((1500.0, 400.0), vp, widget, None, None, Some(at_right.side)).unwrap();
    assert_eq!(
        (moved_back.x, moved_back.side),
        (1358.0, MagnifierSide::BottomLeft),
        "右侧重新有空间也不立即翻回"
    );
    let at_left = place(
        (100.0, 400.0),
        vp,
        widget,
        None,
        None,
        Some(moved_back.side),
    )
    .unwrap();
    assert_eq!(
        (at_left.x, at_left.side),
        (120.0, MagnifierSide::BottomRight),
        "当前方向也放不下时才切换"
    );
}

#[test]
fn toolbar_switch_is_sticky_after_original_direction_becomes_free_again() {
    let widget = (122.0, 180.0);
    let vp = (1920.0, 1080.0);
    let toolbar = r(400.0, 430.0, 760.0, 90.0);
    let blocked = place((500.0, 233.0), vp, widget, Some(toolbar), None, None).unwrap();
    assert_eq!(blocked.side, MagnifierSide::TopRight);
    assert_eq!((blocked.x, blocked.y), (520.0, 33.0));
    let freed_without_history =
        place((500.0, 220.0), vp, widget, Some(toolbar), None, None).unwrap();
    assert_eq!(freed_without_history.side, MagnifierSide::BottomRight);
    let still_top = place(
        (500.0, 220.0),
        vp,
        widget,
        Some(toolbar),
        None,
        Some(blocked.side),
    )
    .unwrap();
    assert_eq!(
        (still_top.x, still_top.y, still_top.side),
        (520.0, 20.0, MagnifierSide::TopRight)
    );
}

#[test]
fn magnifier_hidden_when_viewport_cannot_hold_widget_or_pointer_clearance() {
    assert_eq!(
        place(
            (50.0, 50.0),
            (120.0, 120.0),
            (122.0, 180.0),
            None,
            None,
            None
        ),
        None
    );
    assert_eq!(
        place(
            (f32::NAN, 1.0),
            (1920.0, 1080.0),
            (122.0, 180.0),
            None,
            None,
            None
        ),
        None
    );
}
