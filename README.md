# litecapper

> 用 Rust + [Slint](https://slint.dev/) 写的轻量桌面截图工具。

## 功能

- 全屏截图、区域选择截图与窗口选择截图
- 长截图：自动滚动抓帧并拼接为一张长图
- 区域、全屏与窗口截图共用同一冻结遮罩悬浮标注工作台，整屏或命中的窗口区域直接成为可编辑草稿；复制、保存 PNG 与贴图各有独立动作
- 矩形、椭圆、直线、箭头、自由画笔、文字、马赛克、模糊、聚光灯（拖动时实时压暗四周）与序号标注，支持颜色与尺寸档位、箭头五种线头、就地文字输入、选择删除、撤销重做和快捷键
- 贴图窗口：把最近截图或标注结果置顶显示，可拖动、滚轮缩放与关闭
- 全局快捷键 `Ctrl+Alt+S` 与托盘常驻
- 关于界面：显示 `AboutSlint` 署名与项目许可证全文

逐项状态以 [ROADMAP.md](ROADMAP.md) 为准，使用说明见 [docs/README.md](docs/README.md)。

## 安装

前置条件：

- Rust 稳定版工具链（支持 edition 2024，即 Rust 1.85 及以上），用 [rustup](https://rustup.rs/) 安装
- Linux 构建 Slint 还需系统库（Windows / macOS 无需额外安装）

```bash
# Linux（Debian / Ubuntu）先装系统库
sudo apt-get install -y libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
  libxrandr-dev libxi-dev libfontconfig-dev libgl1-mesa-dev pkg-config

# 拉取 Rust 依赖
cargo fetch
```

## 运行

```bash
cargo run
```

Windows 本机自动化测试若遇到「打开文件 - 安全警告 / 无法验证发布者」，用 `./scripts/dev-sign.ps1` 给 `target\debug\litecapper.exe` 做自签名、加入本机信任并清除来源标记；详见 [.agents/configuration.md](.agents/configuration.md) §10。

## 测试 / 检查

```bash
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
./scripts/check-all.sh   # 一条命令跑完结构门禁、测试与 Lint，与 CI 同源
```

## 目录结构

- `src/` — 源码（入口与业务逻辑）
- `src/ui/` — Slint 界面定义（`*.slint`），由 `build.rs` 在构建期编译为 Rust 绑定
- `tests/` — 测试
- `docs/` — 使用者文档（安装、使用、教程），见 [docs/README.md](docs/README.md)
- `.agents/` — 工程协作文档与 AI skill（流程 / 规格 / 架构 / 配置 / 完成定义 / 发版 / ADR / 扩展点）
- `.agents/specs/` — 模块规格：一份模块一份文件，状态写在文件头部
- `logs/` — 探索日志：vibe 阶段每轮有结论的迭代记一条
- `scripts/` — 辅助脚本（含 `check-all.sh` 一条命令跑完全部检查）

## 开发约定

- 分支：默认分支 `main` 为保护分支，功能走 `feature/<名称>`。
- 模块阶段：`vibe` 直接改代码，`baseline` 先改规格再改代码。判定依据见 `.agents/workflow.md`。
- 提交与本地检查：见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 许可证

本项目采用 [PolyForm Noncommercial License 1.0.0](LICENSE)：仅允许非商业用途，禁止出售、二次打包售卖等商业使用；分发时须附带本许可证与版权声明。详见 [LICENSE](LICENSE)。
第三方依赖的许可证另行登记在 [THIRD-PARTY.md](THIRD-PARTY.md)，供合规审查：Slint 按 Royalty-free 2.0 使用，需保留 Slint 署名（见该文件备注）。
