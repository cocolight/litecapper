# 贡献指南

> 项目：litecapper

> 🤖 使用 AI 编码助手开发时，请先阅读 [AGENTS.md](AGENTS.md)（规则与红线）。

## 分支策略

- 默认分支（`main` 或 `master`，以仓库实际设置为准）为保护分支，不要直接推送。
- 从默认分支切 `feature/<名称>` 分支，一个功能一个分支。

## 提交规范

- Conventional Commits，type 用英文前缀：
  `feat:`（新功能）`fix:`（修复）`docs:`（文档）`test:`（测试）`chore:`（杂项）`refactor:`（重构）`ci:`（CI）。
- 描述可用中文，简明；标题总长 ≤ 72 字符。

## Pull Request

- 向默认分支提 PR，说明做了什么、为什么，并关联 `ROADMAP.md` 对应行。
- 确保本地检查通过（见下）后再提。

## 本地检查

克隆后安装一次钩子，否则 `git commit` 不会跑门禁：

```bash
git config core.hooksPath .githooks
```

一条命令跑完全部检查，与 CI 同源（先按下节装好 Rust 工具链）：

```bash
./scripts/check-all.sh
```

也可以单独跑各项（与 `AGENTS.md` §2 命令表逐字一致）：

```bash
cargo fetch                                # 安装依赖
cargo run                                  # 运行
cargo test                                 # 测试（写入 .agents/test-cmd）
cargo clippy --all-targets -- -D warnings  # Lint（写入 .agents/lint-cmd）
cargo fmt --check                          # 格式化检查
```

结构类断言只有一份，在 `scripts/check-fast.sh`；测试与 Lint 命令各写在 `.agents/test-cmd`、`.agents/lint-cmd` 一行里。其余命令（安装依赖 / 运行 / 格式化检查）按本项目技术栈填写，须与 `AGENTS.md` §2「常用命令」完全一致。

骨架刚填好时跑一次就绪检查，确认没有遗留占位：

```bash
./scripts/check-ready.sh
```

## 改动前先判模块阶段

- `vibe`：直接改代码，有结论的迭代记 `logs/`。
- `draft`：改代码时同步改规格草稿。
- `baseline`：先改 `.agents/specs/` 的规格与验收用例，再改代码，两者同一次提交。

状态判定与回退条件见 `.agents/workflow.md`。

## 发版

发版**单独走一个 PR**，不要混进功能 PR 里顺手做。前置条件与步骤见 `AGENTS.md` §3「发版」，完整清单见 `.agents/releasing.md`。

## 红线与完成定义

- 提交前请阅读 `AGENTS.md` 的「红线」。
- 功能是否算完成，以 `.agents/definition-of-done.md` 为准。

## 许可证

本项目采用 [PolyForm Noncommercial License 1.0.0](LICENSE)：仅限非商业用途，禁止出售、二次打包售卖等商业使用，详见 [LICENSE](LICENSE)。
