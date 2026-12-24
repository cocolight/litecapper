// 箭头线头样式与纯几何：渲染、命中测试和包围盒共用同一份端点与倒钩。

use super::model::Point;

/// 箭头线头样式。界面索引与声明顺序一致，默认保持原来的单向实心。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArrowStyle {
    /// 终点一个实心三角形。
    #[default]
    SingleSolid,
    /// 起点和终点各一个实心三角形。
    DoubleSolid,
    /// 终点两条开口翼线，不填充。
    SingleOpen,
    /// 起点和终点各两条开口翼线，不填充。
    DoubleOpen,
    /// 尾端近发丝，沿方向线性加粗到实心三角头；只朝终点。
    TaperedSolid,
}

impl ArrowStyle {
    /// 全部样式，顺序即工具栏顺序。
    pub const ALL: [Self; 5] = [
        Self::SingleSolid,
        Self::DoubleSolid,
        Self::SingleOpen,
        Self::DoubleOpen,
        Self::TaperedSolid,
    ];

    /// 界面样式索引（0 单实、1 双实、2 单开、3 双开）转样式；越界返回 `None`。
    pub fn from_index(index: i32) -> Option<Self> {
        usize::try_from(index)
            .ok()
            .and_then(|i| Self::ALL.get(i))
            .copied()
    }

    /// 稳定界面索引。
    pub fn index(self) -> i32 {
        match self {
            Self::SingleSolid => 0,
            Self::DoubleSolid => 1,
            Self::SingleOpen => 2,
            Self::DoubleOpen => 3,
            Self::TaperedSolid => 4,
        }
    }

    /// 完整中文名称，用于文档与悬停提示。
    pub fn label(self) -> &'static str {
        match self {
            Self::SingleSolid => "单向实心",
            Self::DoubleSolid => "双向实心",
            Self::SingleOpen => "单向开口",
            Self::DoubleOpen => "双向开口",
            Self::TaperedSolid => "渐粗实心",
        }
    }

    /// 是否在起点也有线头。
    pub fn is_double(self) -> bool {
        matches!(self, Self::DoubleSolid | Self::DoubleOpen)
    }

    /// 线头是否只描边、不填充。
    pub fn is_open(self) -> bool {
        matches!(self, Self::SingleOpen | Self::DoubleOpen)
    }

    /// 是否为由尾端向实心头线性加粗的填充楔形。
    pub fn is_tapered(self) -> bool {
        matches!(self, Self::TaperedSolid)
    }
}

/// 一个线头的尖端、底边中点与左右倒钩，坐标与箭头输入相同。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ArrowHead {
    pub tip: Point,
    pub base: Point,
    pub left: Point,
    pub right: Point,
}

/// 由起止点、描边宽与样式解析出的完整几何。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ArrowGeometry {
    pub style: ArrowStyle,
    pub stroke_width: f32,
    pub shaft_start: Point,
    pub shaft_end: Point,
    pub end_head: ArrowHead,
    pub start_head: Option<ArrowHead>,
    /// 渐粗样式独有的楔形尾部；其他样式为 None。
    pub taper: Option<TaperGeometry>,
}

/// 渐粗箭头的楔形尾部：起点收成一个点，到头底边处加宽到半宽 stroke_width。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TaperGeometry {
    pub tail: Point,
    pub plus_base: Point,
    pub minus_base: Point,
}

impl ArrowGeometry {
    /// 包含全部描边与填充范围的保守包围盒 (x, y, width, height)。
    pub(crate) fn bounds(&self) -> (f32, f32, f32, f32) {
        let mut points = vec![
            self.shaft_start,
            self.shaft_end,
            self.end_head.tip,
            self.end_head.base,
            self.end_head.left,
            self.end_head.right,
        ];
        if let Some(head) = self.start_head {
            points.extend([head.tip, head.base, head.left, head.right]);
        }
        if let Some(taper) = self.taper {
            points.extend([taper.tail, taper.plus_base, taper.minus_base]);
        }
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for point in points {
            min_x = min_x.min(point.x);
            max_x = max_x.max(point.x);
            min_y = min_y.min(point.y);
            max_y = max_y.max(point.y);
        }
        let pad = self.stroke_width * 2.0;
        (
            min_x - pad,
            min_y - pad,
            max_x - min_x + pad * 2.0,
            max_y - min_y + pad * 2.0,
        )
    }
}

/// 实时预览的只读几何（视图逻辑坐标）。与最终栅格化共享同一组头、轴、楔形点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrowPreviewGeometry {
    pub start: Point,
    pub end: Point,
    pub shaft_start: Point,
    pub shaft_end: Point,
    pub end_left: Point,
    pub end_right: Point,
    pub start_left: Point,
    pub start_right: Point,
    pub taper_plus: Point,
    pub taper_minus: Point,
    pub double: bool,
    pub open: bool,
    pub tapered: bool,
}

/// 由视图逻辑端点计算预览几何：换算到物理坐标调用唯一 `geometry`，再把结果映射回视图坐标。
pub fn preview_geometry(
    start: Point,
    end: Point,
    stroke_width: f32,
    view_scale: f32,
    style: ArrowStyle,
) -> Option<ArrowPreviewGeometry> {
    if !start.x.is_finite()
        || !start.y.is_finite()
        || !end.x.is_finite()
        || !end.y.is_finite()
        || !view_scale.is_finite()
        || view_scale <= 0.0
    {
        return None;
    }
    let inverse = 1.0 / view_scale;
    let physical = geometry(
        Point {
            x: start.x * inverse,
            y: start.y * inverse,
        },
        Point {
            x: end.x * inverse,
            y: end.y * inverse,
        },
        stroke_width,
        style,
    )?;
    let map = |point: Point| Point {
        x: point.x * view_scale,
        y: point.y * view_scale,
    };
    let start_head = physical.start_head;
    let taper = physical.taper;
    Some(ArrowPreviewGeometry {
        start,
        end,
        shaft_start: map(physical.shaft_start),
        shaft_end: map(physical.shaft_end),
        end_left: map(physical.end_head.left),
        end_right: map(physical.end_head.right),
        start_left: map(start_head.map_or(physical.end_head.left, |h| h.left)),
        start_right: map(start_head.map_or(physical.end_head.right, |h| h.right)),
        taper_plus: map(taper.map_or(physical.end_head.base, |t| t.plus_base)),
        taper_minus: map(taper.map_or(physical.end_head.base, |t| t.minus_base)),
        double: style.is_double(),
        open: style.is_open(),
        tapered: style.is_tapered(),
    })
}

/// 解析箭头几何；距离小于 1 物理像素、非有限坐标或非正描边宽返回 `None`。
pub(crate) fn geometry(
    from: Point,
    to: Point,
    stroke_width: f32,
    style: ArrowStyle,
) -> Option<ArrowGeometry> {
    if !from.x.is_finite() || !from.y.is_finite() || !to.x.is_finite() || !to.y.is_finite() {
        return None;
    }
    if !stroke_width.is_finite() || stroke_width <= 0.0 {
        return None;
    }
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let length = (dx * dx + dy * dy).sqrt();
    if !length.is_finite() || length < 1.0 {
        return None;
    }
    let ux = dx / length;
    let uy = dy / length;
    // 实心头保留原尺寸；开口头放大并略微张开，避免粗描边把翼线间的空隙盖住。
    let nominal = if style.is_open() {
        (stroke_width * 5.0).max(20.0)
    } else {
        (stroke_width * 4.0).max(14.0)
    };
    // 单向沿用原有 0.6L 上限；双向各让出半个头长，短箭头也不相交。
    let limit = if style.is_double() {
        length * 0.45
    } else {
        length * 0.6
    };
    let head_len = nominal.min(limit);
    let half = head_len * if style.is_open() { 0.55 } else { 0.5 };
    // 法向 (-uy, ux)：左侧 = 底边中点 + 法向×半宽。
    let end_base = Point {
        x: to.x - ux * head_len,
        y: to.y - uy * head_len,
    };
    let end_head = ArrowHead {
        tip: to,
        base: end_base,
        left: Point {
            x: end_base.x - uy * half,
            y: end_base.y + ux * half,
        },
        right: Point {
            x: end_base.x + uy * half,
            y: end_base.y - ux * half,
        },
    };
    let start_head = if style.is_double() {
        let base = Point {
            x: from.x + ux * head_len,
            y: from.y + uy * head_len,
        };
        Some(ArrowHead {
            tip: from,
            base,
            left: Point {
                x: base.x - uy * half,
                y: base.y + ux * half,
            },
            right: Point {
                x: base.x + uy * half,
                y: base.y - ux * half,
            },
        })
    } else {
        None
    };
    let (shaft_start, shaft_end) = if style.is_open() {
        (from, to)
    } else if let Some(start) = start_head {
        // 轴段两端各伸入对应填充头 1px（头很短时按头长收），避免接缝且不反转。
        let overlap = head_len.min(1.0);
        (
            Point {
                x: start.base.x - ux * overlap,
                y: start.base.y - uy * overlap,
            },
            Point {
                x: end_base.x + ux * overlap,
                y: end_base.y + uy * overlap,
            },
        )
    } else {
        // 与历史单向实心箭头完全相同的轴段终点。
        (
            from,
            Point {
                x: end_base.x + ux,
                y: end_base.y + uy,
            },
        )
    };
    let taper = if style.is_tapered() {
        // 底边全宽 2w：从零宽尾端线性长到实心头底边的一半宽，再由更大的三角头收尖。
        let half = stroke_width;
        Some(TaperGeometry {
            tail: from,
            plus_base: Point {
                x: end_base.x - uy * half,
                y: end_base.y + ux * half,
            },
            minus_base: Point {
                x: end_base.x + uy * half,
                y: end_base.y - ux * half,
            },
        })
    } else {
        None
    };
    Some(ArrowGeometry {
        style,
        stroke_width,
        shaft_start,
        shaft_end,
        end_head,
        start_head,
        taper,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn style_indices_round_trip_and_reject_out_of_range() {
        for (index, style) in ArrowStyle::ALL.iter().enumerate() {
            assert_eq!(style.index(), index as i32);
            assert_eq!(ArrowStyle::from_index(index as i32), Some(*style));
        }
        for invalid in [-1, 5, 99, i32::MIN, i32::MAX] {
            assert_eq!(ArrowStyle::from_index(invalid), None);
        }
        assert_eq!(ArrowStyle::default(), ArrowStyle::SingleSolid);
        assert_eq!(ArrowStyle::SingleSolid.label(), "单向实心");
        assert_eq!(ArrowStyle::DoubleSolid.label(), "双向实心");
        assert_eq!(ArrowStyle::SingleOpen.label(), "单向开口");
        assert_eq!(ArrowStyle::DoubleOpen.label(), "双向开口");
        assert_eq!(ArrowStyle::TaperedSolid.label(), "渐粗实心");
        assert!(ArrowStyle::TaperedSolid.is_tapered());
        assert!(!ArrowStyle::TaperedSolid.is_open() && !ArrowStyle::TaperedSolid.is_double());
    }

    #[test]
    fn horizontal_single_solid_keeps_existing_head_and_shaft() {
        let g = geometry(p(10.0, 20.0), p(110.0, 20.0), 4.0, ArrowStyle::SingleSolid).unwrap();
        assert!(close(g.end_head.base.x, 94.0) && close(g.end_head.base.y, 20.0));
        assert!(close(g.end_head.left.x, 94.0) && close(g.end_head.left.y, 28.0));
        assert!(close(g.end_head.right.x, 94.0) && close(g.end_head.right.y, 12.0));
        assert_eq!(g.shaft_start, p(10.0, 20.0));
        assert!(close(g.shaft_end.x, 95.0) && close(g.shaft_end.y, 20.0));
        assert!(g.start_head.is_none());
    }

    #[test]
    fn tapered_solid_has_hairline_tail_wedge_and_solid_triangle_head() {
        let g = geometry(p(10.0, 20.0), p(110.0, 20.0), 4.0, ArrowStyle::TaperedSolid).unwrap();
        assert_eq!(g.style, ArrowStyle::TaperedSolid);
        assert!(g.start_head.is_none(), "渐粗只朝终点");
        assert_eq!(g.end_head.base, p(94.0, 20.0), "终点沿用实心头长 16");
        assert_eq!(g.end_head.left, p(94.0, 28.0));
        assert_eq!(g.end_head.right, p(94.0, 12.0));
        let taper = g.taper.expect("渐粗必须带楔形尾部");
        assert_eq!(taper.tail, p(10.0, 20.0), "尾端收成零宽点");
        assert_eq!(taper.plus_base, p(94.0, 24.0), "头底边半宽等于描边宽 4");
        assert_eq!(taper.minus_base, p(94.0, 16.0));
        assert!(
            g.end_head.left.y > taper.plus_base.y,
            "实心头比楔形底边更宽"
        );
        for style in ArrowStyle::ALL.into_iter().filter(|s| !s.is_tapered()) {
            assert!(
                geometry(p(0.0, 0.0), p(100.0, 0.0), 4.0, style)
                    .unwrap()
                    .taper
                    .is_none()
            );
        }
    }

    #[test]
    fn head_length_follows_stroke_width_and_short_arrow_cap() {
        for (width, expected) in [(2.0, 14.0), (4.0, 16.0), (7.0, 28.0)] {
            let single =
                geometry(p(0.0, 0.0), p(300.0, 0.0), width, ArrowStyle::SingleSolid).unwrap();
            assert!(
                close(single.end_head.base.x, 300.0 - expected),
                "width {width}"
            );
            let double =
                geometry(p(0.0, 0.0), p(300.0, 0.0), width, ArrowStyle::DoubleSolid).unwrap();
            assert!(
                close(double.end_head.base.x, 300.0 - expected),
                "double width {width}"
            );
        }
        let short_single =
            geometry(p(0.0, 0.0), p(10.0, 0.0), 7.0, ArrowStyle::SingleOpen).unwrap();
        assert!(close(short_single.end_head.base.x, 10.0 - 6.0));
        let short_double =
            geometry(p(0.0, 0.0), p(10.0, 0.0), 7.0, ArrowStyle::DoubleOpen).unwrap();
        assert!(close(short_double.end_head.base.x, 10.0 - 4.5));
        let start = short_double.start_head.unwrap();
        assert!(close(start.base.x, 4.5));
    }

    #[test]
    fn open_heads_are_larger_and_wider_so_wings_do_not_look_filled() {
        for (width, expected_len, expected_half) in
            [(2.0, 20.0, 11.0), (4.0, 20.0, 11.0), (7.0, 35.0, 19.25)]
        {
            let solid =
                geometry(p(0.0, 0.0), p(300.0, 0.0), width, ArrowStyle::SingleSolid).unwrap();
            let open = geometry(p(0.0, 0.0), p(300.0, 0.0), width, ArrowStyle::SingleOpen).unwrap();
            let solid_len = solid.end_head.tip.x - solid.end_head.base.x;
            let open_len = open.end_head.tip.x - open.end_head.base.x;
            let solid_half = solid.end_head.left.y - solid.end_head.tip.y;
            let open_half = open.end_head.left.y - open.end_head.tip.y;
            assert!(close(open_len, expected_len), "width {width} 开口头长");
            assert!(close(open_half, expected_half), "width {width} 开口半宽");
            assert!(open_len > solid_len, "width {width} 开口头应更长");
            assert!(open_half > solid_half, "width {width} 开口倒钩应更宽");
            let double_open =
                geometry(p(0.0, 0.0), p(300.0, 0.0), width, ArrowStyle::DoubleOpen).unwrap();
            assert!(close(double_open.end_head.base.x, open.end_head.base.x));
            assert!(close(double_open.start_head.unwrap().left.y, open_half));
        }
    }

    #[test]
    fn diagonal_and_reverse_directions_stay_orthogonal_and_symmetric() {
        for (from, to) in [
            (p(50.0, 50.0), p(10.0, 20.0)),
            (p(0.0, 0.0), p(-60.0, -80.0)),
            (p(5.0, 90.0), p(5.0, 10.0)),
        ] {
            for style in ArrowStyle::ALL {
                let g = geometry(from, to, 4.0, style).unwrap();
                for head in std::iter::once(g.end_head).chain(g.start_head) {
                    let to_tip = (head.tip.x - head.base.x, head.tip.y - head.base.y);
                    let to_left = (head.left.x - head.base.x, head.left.y - head.base.y);
                    let to_right = (head.right.x - head.base.x, head.right.y - head.base.y);
                    assert!(
                        close(to_left.0 * to_tip.0 + to_left.1 * to_tip.1, 0.0),
                        "{style:?}"
                    );
                    assert!(
                        close(to_right.0 * to_tip.0 + to_right.1 * to_tip.1, 0.0),
                        "{style:?}"
                    );
                    assert!(
                        close(to_left.0 + to_right.0, 0.0) && close(to_left.1 + to_right.1, 0.0)
                    );
                    assert!(close(
                        (to_left.0 * to_left.0 + to_left.1 * to_left.1).sqrt(),
                        (to_right.0 * to_right.0 + to_right.1 * to_right.1).sqrt()
                    ));
                }
            }
        }
    }

    #[test]
    fn double_solid_shaft_stays_inside_both_heads_even_for_short_arrows() {
        for length in [1.0, 1.1, 5.0, 10.0, 30.0, 300.0] {
            for width in [2.0, 4.0, 7.0] {
                let g =
                    geometry(p(0.0, 0.0), p(length, 0.0), width, ArrowStyle::DoubleSolid).unwrap();
                let start = g.start_head.unwrap();
                assert!(
                    g.shaft_start.x <= start.base.x && g.shaft_start.x >= -1e-3,
                    "L={length} w={width}"
                );
                assert!(
                    g.shaft_end.x >= g.end_head.base.x && g.shaft_end.x <= length + 1e-3,
                    "L={length} w={width}"
                );
                assert!(
                    g.shaft_end.x > g.shaft_start.x,
                    "轴段不反转 L={length} w={width}"
                );
                assert!(
                    start.base.x < g.end_head.base.x,
                    "两个底边不相交 L={length} w={width}"
                );
            }
        }
    }

    #[test]
    fn open_styles_use_full_shaft_and_skip_degenerate_inputs() {
        for style in [ArrowStyle::SingleOpen, ArrowStyle::DoubleOpen] {
            let g = geometry(p(3.0, 4.0), p(30.0, 40.0), 4.0, style).unwrap();
            assert_eq!(g.shaft_start, p(3.0, 4.0));
            assert_eq!(g.shaft_end, p(30.0, 40.0));
            assert_eq!(g.start_head.is_some(), style.is_double());
        }
        assert!(geometry(p(0.0, 0.0), p(0.5, 0.0), 4.0, ArrowStyle::SingleSolid).is_none());
        assert!(geometry(p(0.0, 0.0), p(f32::NAN, 0.0), 4.0, ArrowStyle::SingleSolid).is_none());
        assert!(geometry(p(0.0, 0.0), p(10.0, 0.0), 0.0, ArrowStyle::SingleSolid).is_none());
        assert!(
            geometry(
                p(0.0, 0.0),
                p(10.0, 0.0),
                f32::INFINITY,
                ArrowStyle::SingleSolid
            )
            .is_none()
        );
    }

    #[test]
    fn bounds_cover_all_heads_and_stroke_padding() {
        let g = geometry(p(10.0, 50.0), p(110.0, 50.0), 4.0, ArrowStyle::DoubleOpen).unwrap();
        let (x, y, w, h) = g.bounds();
        assert!(x <= 10.0 - 8.0 + 1e-4 && x + w >= 110.0 + 8.0 - 1e-4);
        assert!(y <= 50.0 - 8.0 - 8.0 + 1e-4 && y + h >= 50.0 + 8.0 + 8.0 - 1e-4);
    }

    #[test]
    fn preview_geometry_reuses_canonical_points_at_every_scale_and_style() {
        let cases = [
            (20.0, 35.0, 140.0, 35.0),
            (160.0, 90.0, 12.0, 78.0),
            (75.0, 30.0, 76.0, 92.0),
        ];
        let near = |a: Point, b: Point| (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3;
        for style in ArrowStyle::ALL {
            for scale in [1.0f32, 1.25, 1.75] {
                for width in [2.0f32, 4.0, 12.0] {
                    for (x1, y1, x2, y2) in cases {
                        let start = Point { x: x1, y: y1 };
                        let end = Point { x: x2, y: y2 };
                        let physical = geometry(
                            Point {
                                x: x1 / scale,
                                y: y1 / scale,
                            },
                            Point {
                                x: x2 / scale,
                                y: y2 / scale,
                            },
                            width,
                            style,
                        )
                        .unwrap();
                        let preview = preview_geometry(start, end, width, scale, style).unwrap();
                        let mapped = |p: Point| Point {
                            x: p.x * scale,
                            y: p.y * scale,
                        };
                        assert!(near(preview.start, start) && near(preview.end, end));
                        assert!(near(preview.shaft_start, mapped(physical.shaft_start)));
                        assert!(near(preview.shaft_end, mapped(physical.shaft_end)));
                        assert!(near(preview.end_left, mapped(physical.end_head.left)));
                        assert!(near(preview.end_right, mapped(physical.end_head.right)));
                        assert_eq!(preview.double, style.is_double());
                        assert_eq!(preview.open, style.is_open());
                        assert_eq!(preview.tapered, style.is_tapered());
                        if let Some(head) = physical.start_head {
                            assert!(near(preview.start_left, mapped(head.left)));
                            assert!(near(preview.start_right, mapped(head.right)));
                        }
                        if let Some(taper) = physical.taper {
                            assert!(near(preview.taper_plus, mapped(taper.plus_base)));
                            assert!(near(preview.taper_minus, mapped(taper.minus_base)));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn preview_geometry_rejects_invalid_and_uses_physical_minimum_length() {
        let p0 = Point { x: 10.0, y: 20.0 };
        for style in ArrowStyle::ALL {
            let short = Point { x: 10.8, y: 20.0 };
            assert!(preview_geometry(p0, short, 4.0, 1.0, style).is_none());
            assert!(preview_geometry(p0, Point { x: 11.2, y: 20.0 }, 4.0, 1.0, style).is_some());
        }
        assert!(preview_geometry(p0, p0, 4.0, 0.0, ArrowStyle::SingleSolid).is_none());
        assert!(preview_geometry(p0, p0, 4.0, f32::NAN, ArrowStyle::SingleSolid).is_none());
        assert!(preview_geometry(p0, p0, 0.0, 1.0, ArrowStyle::SingleSolid).is_none());
        assert!(
            preview_geometry(
                p0,
                Point {
                    x: f32::NAN,
                    y: 20.0
                },
                4.0,
                1.0,
                ArrowStyle::SingleSolid
            )
            .is_none()
        );
    }
}
