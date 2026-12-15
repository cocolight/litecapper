# litecapper

> 用一句话描述这个项目。

## 功能

- （列出核心功能）

## 安装

<!-- TODO: 填写安装依赖的命令 -->

## 运行

<!-- TODO: 填写运行命令 -->

## 测试 / 检查

<!-- TODO: 填写测试与静态检查命令 -->

## 目录结构

- `src/` — 源码
- `tests/` — 测试
- `docs` — 使用者文档（安装、使用、API 参考、教程）；按需自建
- `.agents/` — 工程协作文档与 AI skill（流程 / 规格 / 架构 / 配置 / 完成定义 / 发版 / ADR / 扩展点）
- `.agents/specs/` — 模块规格：一份模块一份文件，状态写在文件头部
- `logs/` — 探索日志：vibe 阶段每轮有结论的迭代记一条
- `scripts/` — 辅助脚本（含 `check-all.sh` 一条命令跑完全部检查）

## 开发约定

- 分支：默认分支（`main` 或 `master`）为保护分支，功能走 `feature/<名称>`。
- 模块阶段：`vibe` 直接改代码，`baseline` 先改规格再改代码。判定依据见 `.agents/workflow.md`。
- 提交与本地检查：见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 许可证

本项目采用 MIT 许可证，详见 [LICENSE](LICENSE)。
第三方依赖的许可证另行登记在 [THIRD-PARTY.md](THIRD-PARTY.md)，供合规审查。
