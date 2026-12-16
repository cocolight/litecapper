# 文字标注渲染选型（cosmic-text）

- 状态：已接受
- 日期：2026-12-16
- 决策者：litecapper 维护者

## 背景

ADR-0005 决策 3 将文字渲染（字体发现、字形排版）留到实现文字标注前单独选型。ROADMAP #5 要求矩形、箭头、文字叠加到截图上，且预览与导出共用同一 CPU 渲染器；中文输入需要系统字体回退，CI 无显示器环境也要能跑测试。

候选：

- `cosmic-text` 0.19（MIT OR Apache-2.0）：纯 Rust，内置 `fontdb` 系统字体发现、`harfrust` 排版与 `swash` 字形光栅化，支持字体回退。
- `fontdue` / `ab_glyph` + `fontdb`：基础字形栅格化，缺排版与多字体回退，需自行拼接。
- `swash` + `fontdb`：能力足够，但需自写布局、换行与回退逻辑。
- 系统 GDI / DirectWrite：仅 Windows，无法在 CI 跨平台测试，也与「领域模块不依赖窗口句柄」的分层约束冲突。

## 决策

1. 文字标注渲染选用 **`cosmic-text` 0.19**，同步登记 `THIRD-PARTY.md`。
2. `FontSystem` 进程级缓存（`OnceLock<Mutex<...>>`，见 `src/annotate/text.rs`），首次字体发现较慢，后续复用；渲染只在工作线程调用。
3. 用 `SwashCache` 字形像素回调按 source-over 混合写入 `tiny-skia::Pixmap`，与矩形、箭头共用 `annotate::render()`，保证预览与导出结果一致。
4. 无可用字体或文字无法渲染时返回 `AnnotateError::TextFailed`，不静默产出空图。

## 后果

- 正面：支持中文等系统字体回退；纯 Rust 跨平台，Ubuntu CI 可跑文字渲染测试；与 `tiny-skia` 共享同一合成管线。
- 负面：引入 `harfrust`、`fontdb`、`swash` 等传递依赖，编译体积与时间增加；首次字体发现耗时数百毫秒，靠缓存与后台线程兜底。
- 负面：字体发现结果依赖运行环境已安装的字体，极端精简环境可能没有可渲染字体。

## 备选方案

| 方案 | 否决理由 |
|---|---|
| `fontdue` / `ab_glyph` + `fontdb` | 无排版与系统字体回退，中文混排与 emoji 需自行处理 |
| `swash` + `fontdb` 自写布局 | 排版、换行、回退都要维护，工期与质量风险高 |
| 系统 GDI / DirectWrite | 绑定 Windows 且无法跨平台测试，破坏领域模块不依赖窗口句柄的约束 |
| 在 Slint 画布绘制文字再截窗口导出 | 导出依赖窗口与 DPI，预览与导出无法共用渲染器（ADR-0005 已否决） |
