# AGENTS.md — 给 AI 编码助手的行为规则

> 本文件供 AI 编码助手（WorkBuddy / Claude Code / Cursor 等）自动读取。
> **开始任务前先读完本文件；需求含糊时先提问，不要臆造。**

## 0. 项目

litecapper — 用 Rust + Slint 写的轻量截图工具（桌面端）。

**术语与旧称**：AI 用错词会让命名一路漂移。写下核心概念的现行叫法，以及明确不再使用的旧称：

| 概念 | 现行叫法 | 禁用旧称 |
|---|---|---|
| 一次截图产出的图像 | 截图 / `Capture` | 截屏图片、snapshot |
| 用户在屏幕上拖出的矩形范围 | 选区 / `Region` | 选框、框选区域 |
| 截图上叠加的矩形、箭头、文字 | 标注 / `Annotation` | 涂鸦、贴纸 |

## 1. 上下文入口（按任务路由，不要全读）

开任何任务先读本文件；其余按下表按需读，不要一次全读 —— 全读会挤掉代码上下文。

| 你要做什么 | 先读 |
|---|---|
| 判断模块处在 vibe / draft / baseline 哪个阶段 | `.agents/workflow.md` |
| 把一个跑通的模块提炼成规格 | `.agents/workflow.md`、`.agents/spec-template.md` |
| 查某模块的规格与状态 | `.agents/specs/README.md` |
| 记录一轮探索 | `logs/README.md` |
| 判断「算不算做完」 | `.agents/definition-of-done.md` |
| 改代码前确认分层、依赖方向、腐化信号 | `.agents/architecture.md`；选型取舍先查 `.agents/adr/` |
| 沉淀可复用的成功经验 | `.agents/lessons/`（一主题一文件，新增文件登记到本表） |
| 改 Windows 托盘、排查托盘消失 / `os error 5` / 右键菜单 | `.agents/lessons/windows-tray.md`、ADR-0011 |
| 配置仓库 / CI / 分支保护 / 依赖安全 | `.agents/configuration.md` |
| 打 tag、建 Release | `.agents/releasing.md` |
| 动手前查「要加 X 改哪里」 | `.agents/extension-points.md` |
| 改动涉及既有架构取舍 | `.agents/adr/`（先读索引） |
| 新项目刚生成，把骨架填到可开发 | `.agents/skills/project-onboarding/SKILL.md` |
| 把外部能力（skill / MCP / 重工具链）接进来而不入库 | `.agents/local-tooling.md` |
| 加或改 AI skill | `.agents/skills/README.md` |
| 确认当前任务与验收标准 | `ROADMAP.md` |
| 查已归档的历史功能条目 | `.agents/ROADMAP-archive.md`（按需创建） |
| 安装、运行、给使用者的说明 | `README.md`、`docs` 目录 |

> 事实以源码为准：用 `read` 看结构、`grep` 查事实，文档只给坐标。
>
> **读取预算**：一次任务读进来的文档控制在 400 行内。不确定读哪些时跑 `./scripts/context-budget.sh <module>`，它把路由表算成行数。
>
> `.agents/` 是点目录，`grep` 默认搜不到它，所以上表是它唯一可靠的入口。
>
> `.agents/lessons/` 只沉淀经实机或生产验证的成功经验；探索过程、失败记录与验证叙事留在 `logs/`。

> **文档落点**：`.agents/` 是工程协作文档（AI 与人共读），改动须走 §9 同改矩阵；**`docs` 目录只放使用者文档**（安装、使用、API 参考、教程），工程文档一律不进 `docs`。`.agents/` 下新增 `.md` 必须在上表出现，否则 `scripts/check-fast.sh` 拦下。

## 2. 常用命令（可直接复制执行）

> 由项目搭建者首次补全。**未填写前，不得声称「已跑过测试 / 检查」。**

| 目的 | 命令 |
|------|------|
| 安装依赖 | `cargo fetch`（前置：已装 Rust 稳定版工具链；Linux 另需系统库，见 `README.md`） |
| 运行 | `cargo run` |
| 测试 | `cargo test`（已写入 `.agents/test-cmd`，让 check-all 也能跑） |
| Lint | `cargo clippy --all-targets -- -D warnings`（已写入 `.agents/lint-cmd`） |
| 格式化检查 | `cargo fmt --check` |
| 一条命令跑完全部检查（本地与 CI 同源，无需填写） | `./scripts/check-all.sh` |
| 快速门禁（提交前与 CI 同跑，无需填写） | `./scripts/check-fast.sh` |
| 就绪检查（骨架填实后跑一次，无需填写） | `./scripts/check-ready.sh` |
| 生成规格草稿（只搬运素材，需人工填实，无需填写） | `./scripts/spec-draft.sh <module>` |
| 归档已 baseline 模块的日志（无需填写） | `./scripts/log-archive.sh <module>` |
| 算这次任务该读多少文档（无需填写） | `./scripts/context-budget.sh <module>` |

## 3. 工作流

- 默认分支（`main` 或 `master`，以仓库实际设置为准）是保护分支，禁止直接推送。
- 一个功能 = 一个 `feature/<名称>` 分支 = 一个 PR。
- **先判模块状态再动手**：`vibe` 模块直接改代码；`baseline` 模块必须先改 `.agents/specs/` 里的规格与验收用例，再改代码。
- `vibe` 阶段每轮有结论的迭代在 `logs/` 记一条（格式见 `logs/README.md`）；不记日志的探索不算完成。
- 新功能开发前，先在 `ROADMAP.md` 加一行（状态 `planned`、写清改动模块与验收标准），确认后才转 `in-progress` 开干；小改动 / bugfix 无需走计划。
- 提交：Conventional Commits，type 用英文前缀（`feat`/`fix`/`docs`/`test`/`chore`/`refactor`/`ci`）；描述可用中文；标题总长 ≤ 72 字符。
- 每完成一项，更新 `ROADMAP.md` 对应行状态，并在 `CHANGELOG.md` 的 `[Unreleased]` 对应分类补一条。

### 发版（打 tag / 建 Release）

> 发版不是「功能做完」的自然结果，而是一次独立动作：单独走一个 PR，合并后再打 tag。完整清单见 `.agents/releasing.md`。

- **前置**：CI 全绿；`ROADMAP.md` 无 `in-progress` 行；`CHANGELOG.md` 的 `[Unreleased]` 已写全。
- **命名**（三处必须一致）：tag 用 `vX.Y.Z`（带 `v`）；Release title 与 tag 完全相同；`CHANGELOG.md` 版本节写 `[X.Y.Z] - 日期`（**不带** `v`）。
- **顺序**：先改版本号事实源（§8 坐标表指向的那一处）与 `CHANGELOG.md` → 提 PR 合入默认分支 → **在默认分支上**打 tag → 建 Release。
- 未经明确要求，不得 `git tag` / 推送 tag / 建 Release —— 见 §4 红线第 4 条。

## 4. 红线（违反即回滚）

红线分两级：**阻断级**是底线，触碰即回滚；**提醒级**是默认做法，偏离须在 PR 说明里写明理由。

**阻断级（不可触碰）**

1. 不得删除 / 跳过 / 弱化测试（含 `skip`、`xfail`、`#[ignore]`、改断言），不得伪造「测试已通过」。
2. **不得绕过规格**：`baseline` 模块的行为改动，必须先有规格与验收用例的变更。
3. 大改动先确认：单次改动 > 5 个文件 或 > 200 行，先给方案，等确认再动手。
4. 不得擅自 `git commit` / `push` / `push --tags` / `tag` / `rebase` / `reset` / `--force`、创建 Release、切分支或改远程；仅在明确要求时执行。**发版尤其如此**：tag 与 Release 面向使用者、发布后撤不干净，规则见 §3「发版」。
5. 不得为了让检查「变绿」而修改 CI、hook、lint 配置或测试门禁。
6. 不得修改 `.agents/adr/` 中「已接受」的记录（`scripts/check-fast.sh` 判）；变更须新增 ADR。
7. 绝不提交密钥 / token / 私钥 / `.env`（用环境变量或仓库外文件）。

**提醒级（须写明理由）**

8. 含糊需求先提问；同一问题连续 2 次修复失败，停下说明现状并求助。
9. 只改与任务相关的文件，不做无关重构、不顺手改格式。
10. 交付物只写项目相关内容：PR 描述、CHANGELOG、文档、代码注释等面向读者的内容，不得夹带与本项目无关的本地环境 / 工具链 / 沙箱 / 认证等 Agent 运行问题，以及 AI 的执行过程。验证上的妥协若需说明，只在对话或内部日志中讲，不进交付物。
11. 文档写给人看。每节先给结论，句子短，用具体名词。不写元话语，不写「值得注意的是」「众所周知」
    这类填充语。负面清单，命中即改：破折号插入语成墙；①②③④ 编号癖和多事项巨型长条目；辩护式长括号；
    无对应提交的「原先/之前」虚构历史；拟人化修辞对比；营销式分区标题；面向 AI 的过程说明与验证过程叙事。
12. 常驻上下文文档控体积：`AGENTS.md` 不超过 200 行（CI 行数断言）。超限先拆：
    详细内容下沉 `.agents/` 详细版（同 `releasing.md` 之于 §3），本文件只留入口指针与红线。
13. 决策即时沉淀：重要取舍 / 非显而易见的决定，落仓库即生效，不依赖会话记忆——
    小决策随改动记 `CHANGELOG.md` 条目「（理由：一句话）」，需留痕的架构决策新增一条 ADR（§9）。
    对话会消失，仓库才是记忆。
14. 上下文是预算，不是仓库：不整目录读 `.agents/`、不 `cat` 全部 `logs/`、不为改一行代码读完全部 ADR。
15. 加新模块前先查 `.agents/architecture.md` 的「参考实现索引」；同能力域已有参考实现就照它的骨架写。
16. 文档里的引用分两种写法：指向真实文件用 Markdown 链接，举例或命令里的路径放反引号 —— 产物的死链检查按这两种写法分别判定，反引号里的举例不判。

## 5. 完成定义（DoD）

详见 `.agents/definition-of-done.md`。任一功能完成须同时满足：

- [ ] `ROADMAP.md` 该行「验收标准」全部满足
- [ ] 模块状态与规格一致：`baseline` 模块的每条验收用例都有对应测试（真实存在，`check-fast.sh` 判）且通过；PR 描述「验收用例核对」逐条勾过
- [ ] 新增 / 更新对应测试符合测试质量基线（断言行为而非实现、测试名说清场景、拒绝空转断言），全量测试通过
- [ ] Lint 与格式化检查通过
- [ ] 相关文档（README / AGENTS / architecture / ADR / CHANGELOG / 规格）同步更新
- [ ] `CHANGELOG.md` 的 `[Unreleased]` 已记录本次改动
- [ ] `ROADMAP.md` 状态更新为 `done`

## 6. 并发协作（多 AI / 多人）

- 一个分支只由一个执行者写入；动手前先 `git fetch`，避免同文件并发编辑。
- 聚合文件（路由注册表、模块装配、统一导出 / barrel）由主线一次性预填，功能分支只往里注册自己的条目，不并行改写同一处。
- 遇到冲突立即停止并说明，不要擅自 `--force`。

## 7. 安全

- 绝不提交密钥 / token / 私钥。
- `tests/` 必须保持可运行。
- 安全约束写成「新增 X 必须经过 Y」，每条指向唯一入口 —— 形容词管不住 AI，调用点才管得住：

| 能力 | 唯一入口 |
|---|---|
| 身份与权限判定 | 不适用：纯本地桌面工具，无账号体系；屏幕捕获权限由操作系统（如 macOS 录屏授权、Linux xdg-desktop-portal）管理 |
| 入参校验 | 选区坐标校验经 `src/region/geometry.rs` 的 `Selection::to_region`（归一化、DPI 换算、越界裁剪、零面积拒绝），UI 接线不自行换算；设置项经 `src/settings/mod.rs` 与 `src/platform/hotkey.rs` 校验与回退 |
| 错误文案与状态码 | 尚无错误码表；面向用户的错误提示统一经主窗口 `status` 属性（`src/ui/main.slint`）呈现 |

## 8. 单一事实源坐标

> 本表只给「去哪查」，不给「查到什么」。事实层（版本号、协议、配置项、数据结构）一律以代码为准。
> 搭建新项目时把下表补全——这是 AI 最高频的查阅入口，留空等于让 AI 每次全仓搜索。
> 任何文档都**不得**维护「完整文件清单 / 完整设置项清单」这类每次提交都漂移的枚举；源码是唯一事实源。

| 契约 / 事实 | 唯一事实源在哪 |
|---|---|
| 模块行为契约（应然） | `.agents/specs/<module>.md` |
| 模块实际行为（实然） | 源码与测试 |
| 配置项 / 设置键 | `src/settings/mod.rs` 的 `Settings` 字段与默认值（文件位置与键名登记见 `.agents/configuration.md`「用户设置」） |
| 外部接口契约 | 暂无（纯本地应用，不调用外部服务） |
| 数据结构与存储 | 截图帧只在内存（`src/export/mod.rs` 的 `LatestFrame`）；导出的 PNG 落盘目录与命名规则见 `src/export/naming.rs` |
| 关键算法或业务规则 | 选区几何与逻辑/物理像素换算在 `src/region/geometry.rs`（`Selection` / `Region`）；其余已定选型见 `.agents/adr/0003`/`0004`/`0005` |
| 版本号 | `Cargo.toml` 的 `[package].version`（发版时只改这一处，不要在 README 或文档里另抄一份） |
| 第三方依赖许可证 | `THIRD-PARTY.md`（每引入一个直接依赖须登记：许可证 SPDX 标识、用途、是否随分发） |

## 9. 同改矩阵

> 改了什么，同一回合必须过一遍哪些地方；只改一处导致两份文档打架是禁止的。

| 改了什么 | 同回合必须过一遍 |
|---|---|
| `.agents/` 下新增 / 改名 / 删除 `.md` | §1 路由表（漏了 `scripts/check-fast.sh` 会拦） |
| 模块升 `baseline` / 回退 | `.agents/specs/README.md` 模块清单；`ROADMAP.md` 的「阶段」列；§8 坐标表 |
| 验收用例增删改 | 规格的「验收用例」表 + 对应测试 |
| 日志归档（`log-archive.sh`） | 规格的「变更记录」+ `logs/archive/<module>.md` |
| 架构 / 分层 / 不变式 | `.agents/architecture.md`；需要留痕的追加 `.agents/adr/` |
| 配置项 / 设置键 / 命令行参数 | `.agents/configuration.md` + §8 坐标表对应行 |
| 命令或门禁 | §2 常用命令 → `CONTRIBUTING.md` → `scripts/check-fast.sh` → `.github/workflows/build.yml`，四处必须一致 |
| `scripts/check-fast.sh` 或 `.githooks/` | CI 调用同一步：本地与 CI 共用一份断言，不得各写一遍 |
| 红线 / DoD | `.agents/definition-of-done.md` 同步（不得放宽） |
| 章节标题 | 全仓扫一遍按「§N」引用本文件的地方 |
| 决策理由变更 | 新增一条 ADR，`.agents/adr/` 旧记录原样保留 |
| 发版（打 tag / 建 Release） | 按 §3「发版」与 `.agents/releasing.md` 的清单执行；同一回合过一遍：tag 与 Release title 都是 `vX.Y.Z`、`CHANGELOG.md` 版本节是 `[X.Y.Z] - 日期`（不带 v）且顶部已补回空的 `[Unreleased]`、§8 坐标表指向的版本号事实源已同步 |
