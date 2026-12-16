// 长截图拼接测试：重叠去重、吸顶元素只出现一次、停止与错误条件（跨平台可跑）。

use litecapper::capture::Frame;
use litecapper::stitch::{find_scroll_offset, stitch_frames};

use litecapper::stitch::{PushOutcome, StitchError, Stitcher};

const WIDTH: u32 = 12;

fn source_row(index: u32) -> Vec<u8> {
    let mut row = Vec::with_capacity(WIDTH as usize * 4);
    for x in 0..WIDTH {
        let noise = ((x * 13) % 17) as u8;
        row.extend_from_slice(&[
            ((index * 37 + 11) % 241) as u8 ^ noise,
            ((index * 73 + 29) % 251) as u8,
            ((index * 109 + 47) % 239) as u8,
            255,
        ]);
    }
    row
}

fn header_row() -> Vec<u8> {
    let mut row = Vec::with_capacity(WIDTH as usize * 4);
    for _ in 0..WIDTH {
        row.extend_from_slice(&[12, 34, 56, 255]);
    }
    row
}

/// 构造滚动到 `scroll` 处、视口高 `view_height` 的帧；`header_rows` 为顶部吸顶元素高度。
fn frame_at(scroll: u32, view_height: u32, header_rows: u32) -> Frame {
    let mut rgba = Vec::with_capacity((WIDTH * view_height * 4) as usize);
    for y in 0..view_height {
        if y < header_rows {
            rgba.extend_from_slice(&header_row());
        } else {
            let source_index = scroll + (y - header_rows);
            rgba.extend_from_slice(&source_row(source_index));
        }
    }
    Frame {
        width: WIDTH,
        height: view_height,
        rgba,
        origin_x: 100,
        origin_y: 200,
        scale_factor: 1.5,
    }
}

fn row_of(frame: &Frame, y: u32) -> &[u8] {
    let start = (y * WIDTH * 4) as usize;
    &frame.rgba[start..start + WIDTH as usize * 4]
}

#[test]
fn stitch_removes_overlap_and_increases_height() {
    let frames: Vec<Frame> = [0, 10, 20, 30]
        .into_iter()
        .map(|scroll| frame_at(scroll, 32, 0))
        .collect();

    let stitched = stitch_frames(&frames).expect("连续重叠帧应可拼接");
    assert_eq!(stitched.width, WIDTH);
    assert_eq!(stitched.height, 62, "高度应为单帧 + 三次滚动增量");
    assert!(stitched.height > frames[0].height);
    assert_eq!(
        (stitched.origin_x, stitched.origin_y, stitched.scale_factor),
        (100, 200, 1.5)
    );
    for y in 0..62u32 {
        assert_eq!(
            row_of(&stitched, y),
            source_row(y).as_slice(),
            "输出第 {y} 行应等于源内容，重叠区不应重复"
        );
    }
}

#[test]
fn stitch_keeps_sticky_header_only_once() {
    let frames: Vec<Frame> = [0, 20, 40]
        .into_iter()
        .map(|scroll| frame_at(scroll, 64, 8))
        .collect();

    let stitched = stitch_frames(&frames).expect("带吸顶元素的帧应可拼接");
    assert_eq!(stitched.height, 104);

    let header = header_row();
    for y in 0..8u32 {
        assert_eq!(row_of(&stitched, y), header.as_slice(), "顶部应为吸顶元素");
    }
    let header_count = (0..stitched.height)
        .filter(|y| row_of(&stitched, *y) == header.as_slice())
        .count();
    assert_eq!(header_count, 8, "吸顶元素只应出现一次");

    for source_index in 0..96u32 {
        let output_y = 8 + source_index;
        assert_eq!(
            row_of(&stitched, output_y),
            source_row(source_index).as_slice(),
            "吸顶元素下方内容应连续无重复"
        );
    }
}

#[test]
fn find_scroll_offset_detects_delta_with_sticky_header() {
    let upper = frame_at(0, 64, 8);
    let lower = frame_at(20, 64, 8);
    assert_eq!(find_scroll_offset(&upper, &lower), Some(20));
}

#[test]
fn stitch_rejects_empty_and_identical_frames() {
    assert_eq!(stitch_frames(&[]), Err(StitchError::EmptyInput));

    let single = frame_at(0, 32, 0);
    assert_eq!(
        stitch_frames(std::slice::from_ref(&single)),
        Err(StitchError::NoScroll)
    );

    let same = vec![single.clone(), single];
    assert_eq!(stitch_frames(&same), Err(StitchError::NoScroll));
}

#[test]
fn stitch_rejects_mismatched_frame_sizes() {
    let first = Frame {
        width: 16,
        height: 8,
        rgba: vec![0; 16 * 8 * 4],
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    };
    let second = Frame {
        width: 12,
        height: 8,
        rgba: vec![0; 12 * 8 * 4],
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    };
    assert_eq!(
        stitch_frames(&[first, second]),
        Err(StitchError::SizeMismatch)
    );
}

#[test]
fn stitcher_reports_no_overlap_when_scroll_exceeds_viewport() {
    let mut stitcher = Stitcher::new(frame_at(0, 32, 0)).expect("首帧有效");
    let outcome = stitcher
        .push(frame_at(30, 32, 0))
        .expect("推送应返回状态而非报错");
    assert_eq!(outcome, PushOutcome::NoOverlap);
    assert_eq!(stitcher.height(), 32, "无重叠时不应追加行");
}

#[test]
fn stitcher_reports_unchanged_for_identical_next_frame() {
    let mut stitcher = Stitcher::new(frame_at(0, 32, 0)).expect("首帧有效");
    let outcome = stitcher
        .push(frame_at(0, 32, 0))
        .expect("推送应返回状态而非报错");
    assert_eq!(outcome, PushOutcome::Unchanged);
    assert_eq!(stitcher.height(), 32);
}
