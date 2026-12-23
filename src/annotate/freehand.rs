// 自由画笔轨迹处理：纯逻辑、坐标一律为底图物理像素。
//
// 原始指针事件先去掉近重复采样并做一次轻度平滑，再用 Ramer–Douglas–Peucker
// 保留形状转折；点数仍超过上限时逐步放宽容差，保证一条笔画不会携带过量数据点。

use super::model::Point;

/// 轻点或过短抖动不构成笔画的最小轨迹长度（物理像素）。
pub const MIN_STROKE_LENGTH: f32 = 4.0;
/// 单条笔画保留的最多点数上限。
pub const MAX_STROKE_POINTS: usize = 256;
/// 相邻原始采样点小于该距离视为重复（物理像素）。
const MIN_SAMPLE_SPACING: f32 = 1.5;
/// 首轮折线简化容差（物理像素）。
const BASE_EPSILON: f32 = 1.0;

/// 把原始指针轨迹变成可渲染的自由画笔折线。
///
/// - 忽略非有限坐标与近重复采样，保留起点并让终点跟到松开位置；
/// - 累计路径短于 [`MIN_STROKE_LENGTH`] 返回 `None`（轻点不产生笔迹）；
/// - 对内部点做 1:2:1 加权平滑，再用 RDP 简化；
/// - 输出点数不超过 [`MAX_STROKE_POINTS`]，始终至少两个点。
pub fn simplify_stroke(raw: &[Point]) -> Option<Vec<Point>> {
    let dense = dedup_samples(raw);
    if dense.len() < 2 || path_length(&dense) < MIN_STROKE_LENGTH {
        return None;
    }
    let smoothed = smooth_interior(&dense);
    let mut epsilon = BASE_EPSILON;
    let mut simplified = rdp(&smoothed, epsilon);
    while simplified.len() > MAX_STROKE_POINTS && epsilon < 1.0e6 {
        epsilon *= 1.5;
        simplified = rdp(&smoothed, epsilon);
    }
    if simplified.len() < 2 {
        return None;
    }
    simplified.truncate(MAX_STROKE_POINTS.max(2));
    Some(simplified)
}

/// 折线累计长度（物理像素）。
pub fn path_length(points: &[Point]) -> f32 {
    points
        .windows(2)
        .map(|pair| distance(pair[0], pair[1]))
        .sum()
}

fn distance(a: Point, b: Point) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

fn dedup_samples(raw: &[Point]) -> Vec<Point> {
    let mut dense: Vec<Point> = Vec::new();
    for &point in raw {
        if !point.x.is_finite() || !point.y.is_finite() {
            continue;
        }
        match dense.last().copied() {
            None => dense.push(point),
            Some(last) if distance(last, point) < MIN_SAMPLE_SPACING => {
                // 起点保持不动；后续的密集采样用最新位置覆盖，松开点不会被吃掉。
                if dense.len() >= 2
                    && let Some(tail) = dense.last_mut()
                {
                    *tail = point;
                }
            }
            Some(_) => dense.push(point),
        }
    }
    dense
}

/// 端点固定，内部点取相邻三点的 1:2:1 加权平均，压掉手抖高频噪声。
fn smooth_interior(points: &[Point]) -> Vec<Point> {
    let mut smoothed = points.to_vec();
    if points.len() < 3 {
        return smoothed;
    }
    for index in 1..points.len() - 1 {
        let previous = points[index - 1];
        let current = points[index];
        let next = points[index + 1];
        smoothed[index] = Point {
            x: (previous.x + 2.0 * current.x + next.x) / 4.0,
            y: (previous.y + 2.0 * current.y + next.y) / 4.0,
        };
    }
    smoothed
}

fn rdp(points: &[Point], epsilon: f32) -> Vec<Point> {
    let count = points.len();
    if count <= 2 {
        return points.to_vec();
    }
    let mut keep = vec![false; count];
    keep[0] = true;
    keep[count - 1] = true;
    let mut ranges = vec![(0usize, count - 1)];
    while let Some((start, end)) = ranges.pop() {
        if end <= start + 1 {
            continue;
        }
        let mut farthest = 0.0f32;
        let mut split = start;
        for (offset, point) in points[start + 1..end].iter().enumerate() {
            let deviation = distance_to_segment(*point, points[start], points[end]);
            if deviation > farthest {
                farthest = deviation;
                split = start + 1 + offset;
            }
        }
        if farthest > epsilon {
            keep[split] = true;
            ranges.push((start, split));
            ranges.push((split, end));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(point, kept)| kept.then_some(*point))
        .collect()
}

fn distance_to_segment(point: Point, start: Point, end: Point) -> f32 {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length_sq = dx * dx + dy * dy;
    if length_sq <= f32::EPSILON {
        return distance(point, start);
    }
    let t = (((point.x - start.x) * dx + (point.y - start.y) * dy) / length_sq).clamp(0.0, 1.0);
    let projection = Point {
        x: start.x + t * dx,
        y: start.y + t * dy,
    };
    distance(point, projection)
}
