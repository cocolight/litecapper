//! ROADMAP #27 的基线测量入口。仅用代表性合成帧，不读取屏幕、不改用户剪贴板。
//! 运行 ./scripts/perf-baseline.sh（自动使用 release 构建）。

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use litecapper::annotate::{self, Annotation, ArrowStyle, Color, Point, SizeLevel, ToolKind};
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::capture::Frame;
use litecapper::export::{self, ExportOptions};
use litecapper::region::Region;

struct CountingAllocator;
static CURRENT_BYTES: AtomicIsize = AtomicIsize::new(0);
static PEAK_BYTES: AtomicIsize = AtomicIsize::new(0);
static TOTAL_ALLOCATED: AtomicU64 = AtomicU64::new(0);

#[inline]
fn record_alloc(size: usize) {
    TOTAL_ALLOCATED.fetch_add(size as u64, Ordering::Relaxed);
    let current = CURRENT_BYTES.fetch_add(size as isize, Ordering::Relaxed) + size as isize;
    PEAK_BYTES.fetch_max(current, Ordering::Relaxed);
}

#[inline]
fn record_free(size: usize) {
    CURRENT_BYTES.fetch_sub(size as isize, Ordering::Relaxed);
}

// 统计进程 Rust 全局分配器的累计申请字节与额外峰值；原生库私有分配不在其中。
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            record_alloc(layout.size());
        }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            record_alloc(layout.size());
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        record_free(layout.size());
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
        if !new_ptr.is_null() {
            record_free(layout.size());
            record_alloc(new_size);
        }
        new_ptr
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[derive(Clone, Copy)]
struct Sample {
    elapsed: Duration,
    allocated: u64,
    peak_extra: i64,
}

fn measure_once<T>(mut operation: impl FnMut() -> T) -> Sample {
    let base_total = TOTAL_ALLOCATED.load(Ordering::Relaxed);
    let base_current = CURRENT_BYTES.load(Ordering::Relaxed);
    PEAK_BYTES.store(base_current, Ordering::Relaxed);
    let started = Instant::now();
    let output = black_box(operation());
    let elapsed = started.elapsed();
    let allocated = TOTAL_ALLOCATED
        .load(Ordering::Relaxed)
        .saturating_sub(base_total);
    let peak_extra = (PEAK_BYTES.load(Ordering::Relaxed) - base_current).max(0) as i64;
    drop(output);
    Sample {
        elapsed,
        allocated,
        peak_extra,
    }
}

struct Row {
    name: &'static str,
    iterations: usize,
    median_us: f64,
    p95_us: f64,
    min_us: f64,
    max_us: f64,
    median_allocated: u64,
    median_peak: i64,
}

fn percentile(sorted: &[f64], percent: usize) -> f64 {
    let rank = (percent * sorted.len()).div_ceil(100).max(1);
    sorted[rank - 1]
}

fn benchmark<T>(
    name: &'static str,
    samples: usize,
    warmup: usize,
    mut operation: impl FnMut() -> T,
) -> Row {
    for _ in 0..warmup {
        let _ = measure_once(&mut operation);
    }
    let measured: Vec<Sample> = (0..samples).map(|_| measure_once(&mut operation)).collect();
    let mut times: Vec<f64> = measured
        .iter()
        .map(|s| s.elapsed.as_secs_f64() * 1_000_000.0)
        .collect();
    times.sort_by(f64::total_cmp);
    let mut allocated: Vec<u64> = measured.iter().map(|s| s.allocated).collect();
    allocated.sort_unstable();
    let mut peaks: Vec<i64> = measured.iter().map(|s| s.peak_extra).collect();
    peaks.sort_unstable();
    Row {
        name,
        iterations: samples,
        median_us: percentile(&times, 50),
        p95_us: percentile(&times, 95),
        min_us: times[0],
        max_us: *times.last().unwrap(),
        median_allocated: allocated[allocated.len() / 2],
        median_peak: peaks[peaks.len() / 2],
    }
}

fn gradient(width: u32, height: u32) -> Frame {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[
                (x * 251 / width.max(1)) as u8,
                (y * 241 / height.max(1)) as u8,
                ((x + y * 3) * 17 % 251) as u8,
                255,
            ]);
        }
    }
    Frame {
        width,
        height,
        rgba,
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    }
}

fn vector_workload(width: f32, height: f32) -> Vec<Annotation> {
    let unit = height / 480.0;
    let thick = (4.0 * unit).max(2.0);
    let colors = [
        Color::rgb(255, 59, 48),
        Color::rgb(0, 199, 190),
        Color::rgb(255, 204, 0),
        Color::rgb(88, 86, 214),
    ];
    let mut items = Vec::new();
    for (index, color) in colors.into_iter().enumerate() {
        let i = index as f32;
        let x = width * (0.06 + i * 0.055);
        let y = height * (0.08 + i * 0.055);
        let w = width * 0.42;
        let h = height * 0.24;
        items.push(Annotation::Rect {
            x,
            y,
            width: w,
            height: h,
            color,
            stroke_width: thick,
        });
        items.push(Annotation::Ellipse {
            x: x + w * 0.15,
            y: y + h + 8.0 * unit,
            width: w * 0.68,
            height: h * 0.68,
            color,
            stroke_width: thick,
        });
        items.push(Annotation::Line {
            from: Point { x, y: height - y },
            to: Point {
                x: x + w,
                y: height - y - h,
            },
            color,
            stroke_width: thick,
        });
        items.push(Annotation::Arrow {
            from: Point {
                x: x + w * 0.2,
                y: y + h * 1.8,
            },
            to: Point {
                x: x + w,
                y: y + h * 1.25,
            },
            color,
            stroke_width: thick,
            arrow_style: ArrowStyle::ALL[index % ArrowStyle::ALL.len()],
        });
    }
    for (index, color) in colors.into_iter().take(2).enumerate() {
        let points: Vec<Point> = (0..36)
            .map(|step| {
                let t = step as f32 / 35.0;
                Point {
                    x: width * (0.1 + t * 0.78),
                    y: height * (0.66 + index as f32 * 0.11)
                        + (t * std::f32::consts::TAU * 3.0).sin() * height * 0.025,
                }
            })
            .collect();
        items.push(Annotation::Freehand {
            points,
            color,
            stroke_width: thick,
        });
        items.push(Annotation::Text {
            x: width * (0.55 + index as f32 * 0.17),
            y: height * 0.12,
            content: format!("基线 {index}"),
            font_size: 24.0 * unit,
            color,
        });
        items.push(Annotation::Number {
            x: width * (0.72 + index as f32 * 0.08),
            y: height * 0.42,
            number: index as u32 + 1,
            color,
            radius: 14.0 * unit,
            font_size: 18.0 * unit,
        });
    }
    items
}

fn effect_workload() -> Vec<Annotation> {
    vec![
        Annotation::Spotlight {
            x: 140.0,
            y: 100.0,
            width: 320.0,
            height: 200.0,
            dim: 90,
        },
        Annotation::Mosaic {
            x: 80.0,
            y: 50.0,
            width: 160.0,
            height: 110.0,
            block_size: 12,
        },
        Annotation::Blur {
            x: 360.0,
            y: 190.0,
            width: 190.0,
            height: 140.0,
            radius: 8,
        },
        Annotation::Rect {
            x: 120.0,
            y: 80.0,
            width: 400.0,
            height: 300.0,
            color: Color::rgb(255, 59, 48),
            stroke_width: 5.0,
        },
    ]
}

fn pin_image_prepare(frame: &Frame) -> slint::Image {
    // 与 shell 的 frame_to_image 相同：只测交给 Slint 前的内存转换，不含 GPU 上传或显示。
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        &frame.rgba,
        frame.width,
        frame.height,
    );
    slint::Image::from_rgba8(buffer)
}

fn main() {
    if cfg!(debug_assertions) {
        eprintln!("perf_baseline 必须用 --release 运行：./scripts/perf-baseline.sh");
        std::process::exit(2);
    }
    annotate::warm_up_font_system();
    let frame_1080 = Arc::new(gradient(1920, 1080));
    let frame_4k = Arc::new(gradient(3840, 2160));
    let full_1080 = vector_workload(1920.0, 1080.0);
    let full_4k = vector_workload(3840.0, 2160.0);
    let local = vector_workload(640.0, 480.0);
    let effects = effect_workload();
    let region_1080 = Region {
        x: 180,
        y: 140,
        width: 640,
        height: 480,
    };
    let region_4k = Region {
        x: 640,
        y: 420,
        width: 640,
        height: 480,
    };

    let mut rows = Vec::new();
    rows.push(benchmark("render.whole.1080p_22annotations", 21, 2, || {
        annotate::render(&frame_1080, &full_1080).expect("基准输入应有效")
    }));
    rows.push(benchmark("render.whole.4k_22annotations", 21, 2, || {
        annotate::render(&frame_4k, &full_4k).expect("基准输入应有效")
    }));
    rows.push(benchmark(
        "render.region.vectors.1080p_640x480",
        21,
        2,
        || annotate::render_in_region(&frame_1080, region_1080, &local).expect("基准输入应有效"),
    ));
    rows.push(benchmark("render.region.vectors.4k_640x480", 21, 2, || {
        annotate::render_in_region(&frame_4k, region_4k, &local).expect("基准输入应有效")
    }));
    rows.push(benchmark("render.region.effects.4k_640x480", 15, 2, || {
        annotate::render_in_region(&frame_4k, region_4k, &effects).expect("基准输入应有效")
    }));

    // 复制只测应用侧一致性校验与借用准备；不触碰系统剪贴板，避免覆盖用户内容。
    rows.push(benchmark("export.copy_app_prepare.1080p", 51, 3, || {
        frame_1080.has_consistent_buffer()
    }));
    rows.push(benchmark("export.copy_app_prepare.4k", 51, 3, || {
        frame_4k.has_consistent_buffer()
    }));

    // 工作区内临时目录：脚本已切换到仓库根；不依赖系统 TEMP 的权限，也不污染用户文件。
    let scratch = std::path::PathBuf::from("target/perf-baseline-scratch")
        .join(std::process::id().to_string());
    std::fs::create_dir_all(&scratch).expect("应能创建临时基准目录");
    let options_1080 = ExportOptions {
        save_dir: Some(scratch.clone()),
        copy_to_clipboard: false,
    };
    let options_4k = options_1080.clone();
    rows.push(benchmark("export.save_png.1080p", 5, 1, || {
        export::save_png_only(&frame_1080, &options_1080).expect("1080p PNG 应写入临时目录")
    }));
    rows.push(benchmark("export.save_png.4k", 3, 1, || {
        export::save_png_only(&frame_4k, &options_4k).expect("4k PNG 应写入临时目录")
    }));
    let _ = std::fs::remove_dir_all(&scratch);

    rows.push(benchmark("export.pin_image_prepare.1080p", 15, 2, || {
        pin_image_prepare(&frame_1080)
    }));
    rows.push(benchmark("export.pin_image_prepare.4k", 15, 2, || {
        pin_image_prepare(&frame_4k)
    }));

    // 历史：128 条含 32 点自由画笔的完整撤销+重做循环，报告每循环耗时与分配。
    let mut history = AnnotationSession::open(gradient(320, 240));
    history.set_tool(ToolKind::Freehand);
    history.set_size(SizeLevel::Medium);
    for index in 0..128 {
        let points: Vec<Point> = (0..32)
            .map(|step| Point {
                x: 10.0 + step as f32 * 2.0,
                y: 20.0 + index as f32 * 0.1 + step as f32 * 0.25,
            })
            .collect();
        assert!(history.add_freehand(&points));
    }
    assert_eq!(history.annotations().len(), 128);
    rows.push(benchmark("history.undo_redo_cycle_of_128", 21, 1, || {
        while history.can_undo() {
            black_box(history.undo());
        }
        while history.can_redo() {
            black_box(history.redo());
        }
        assert_eq!(history.annotations().len(), 128);
    }));

    println!("## 场景");
    println!();
    println!(
        "- 合成不透明 RGBA 帧：1080p = 1920×1080，4K = 3840×2160；桌面抓屏和真实窗口合成不在计时内。"
    );
    println!(
        "- 整帧/局部矢量负载：22 个标注（矩形、椭圆、直线、箭头、自由画笔、文字、序号），字体已预热；区域固定 640×480，坐标已转换为局部坐标。"
    );
    println!("- 局部效果负载：聚光灯、马赛克、模糊、跨界矩形；只统计返回目标区域的帧。");
    println!(
        "- 复制只测应用侧 has_consistent_buffer 与借用准备；系统剪贴板传输未自动覆盖用户内容，不纳入默认基线。"
    );
    println!("- 保存 PNG 使用真实编码与写临时文件，结束后删除；数值包含文件系统和缓存状态影响。");
    println!(
        "- 贴图准备采用与 frame_to_image 相同的 SharedPixelBuffer 复制 + Image::from_rgba8；不含真实窗口创建、GPU 上传或显示。"
    );
    println!(
        "- 历史负载为 128 条已添加的自由画笔；每个样本完整撤销 128 步再重做 128 步，共测量 256 次历史操作。"
    );
    println!("- 每项先预热；时间只覆盖调用本身，结果释放不计入墙钟，其分配仍计入累计申请字节。");
    println!(
        "- 分配统计为进程 Rust 全局分配器；原生库私有堆不完整，跨机器比较以趋势和同机前后对照为准。"
    );
    println!();
    println!("## 原始汇总");
    println!();
    println!(
        "| 场景 | 样本/次 | 中位 µs | P95 µs | 最小 µs | 最大 µs | 分配/次（中位） | 额外峰值内存（中位） |"
    );
    println!("|---|---:|---:|---:|---:|---:|---:|---:|");
    for row in &rows {
        println!(
            "| {} | {} | {:.2} | {:.2} | {:.2} | {:.2} | {} B | {} B |",
            row.name,
            row.iterations,
            row.median_us,
            row.p95_us,
            row.min_us,
            row.max_us,
            row.median_allocated,
            row.median_peak
        );
    }
    println!();
    println!(
        "环境：{} {}，逻辑 CPU {}，处理器标识：{}，litecapper {}{}。",
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(0),
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "未知".to_string()),
        env!("CARGO_PKG_VERSION"),
        if cfg!(debug_assertions) {
            "，debug"
        } else {
            "，release"
        }
    );
}
