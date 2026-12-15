---
name: project-onboarding
description: 新项目由模板生成后，用它把骨架逐项填到可开发状态；check-ready.sh 还是红的时候使用
---

# 项目开工（onboarding）

适用时机：仓库刚由模板生成，`./scripts/check-ready.sh` 还报 ✗。

## 怎么用

1. 先跑 `./scripts/check-ready.sh`，把它报的每条 ✗ 当待办清单。
2. 按下面的顺序改，每改完一组重跑一次。
3. 全部变绿后再跑 `./scripts/check-all.sh`；两条都过才算可开发。

## 顺序（不要跳步）

1. `AGENTS.md`：§0 写实一句话项目说明；§2 五行命令换成真实命令；§8 坐标表每行指向唯一事实源。
2. `.agents/test-cmd` 与 `.agents/lint-cmd`：各写一行；写完 `./scripts/check-all.sh` 应能看到这两步真在跑。
3. `.github/workflows/build.yml`：「安装依赖（未就绪）」step 换成真实命令。判据是 `./scripts/check-ready.sh` 不再报它，**不要只把 step 名里的「（未就绪）」去掉**。
4. `README.md`：三处 `<!-- TODO -->` 换成安装 / 运行 / 测试命令。
5. `ROADMAP.md`：写首批功能，「阶段」列按 `.agents/workflow.md` 判，新模块一律从 `vibe` 起。
6. `THIRD-PARTY.md`：换掉示例行，按实际直接依赖登记；确实没有依赖就把示例行改成「暂无直接依赖」。
7. `CONTRIBUTING.md`：「本地检查」与 `AGENTS.md` §2 逐字一致。
8. GitHub 设置（不是文件）：启用 Actions、Workflow permissions 收紧为只读、默认分支开保护，required check 名等于 job 名 `test`。

## 完成判据

- `./scripts/check-ready.sh` 退出码 0
- `./scripts/check-all.sh` 通过

两条都绿之前，不得声称「已跑过测试 / 检查」，验证结论标注「未验证」。

## 不要做

- 不要删占位行让检查变绿：改的是真实命令与真实值。
- 不要顺手写规格：第一个模块从 `vibe` 开始，判定见 `.agents/workflow.md`。
- 不要一次改十几个文件再跑检查：每步都过一遍 `check-ready.sh`，出错时才知道是哪一步。
