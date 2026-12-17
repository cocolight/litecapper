# 模块规格库

本目录存放已进入 `draft` / `baseline` 的模块规格，一份模块一份文件：`<module>.md`。

- 流程与状态判定见 [`workflow.md`](../workflow.md)。
- 新建规格：用 `./scripts/spec-draft.sh <module>` 生成草稿，或复制 [`spec-template.md`](../spec-template.md) 改名后逐节填实。
- 没有本目录文件的模块视为 `vibe` 状态，属正常情况，不需要登记。

## 模块清单

人工维护。每次升 baseline、回退或归档时更新本表。

`scripts/check-fast.sh` 双向比对：有规格文件但本表没登记、本表标了 `draft` / `baseline` 却找不到文件、状态与规格头部不一致，三种都会红。表里的 `（示例模块）` 行按占位跳过。

| 模块 | 状态 | 代码位置 | 规格文件 | 基线版本 |
|---|---|---|---|---|
| `region` | baseline | `src/region/` | [`region.md`](region.md) | `9a7c781` |
| `capture` | baseline | `src/capture/` | [`capture.md`](capture.md) | `9a7c781` |
| `export` | baseline | `src/export/` | [`export.md`](export.md) | `9a7c781` |
| `stitch` | baseline | `src/stitch/` | [`stitch.md`](stitch.md) | `9a7c781` |

状态取值：`draft` / `baseline`。已废弃模块的规格移到 `archive/`，在本表备注里写明。

## 约定

1. 规格文件名用模块目录名或一级域名词，不要用序号或人名。
2. 一个规格文件只描述一个模块；跨模块的契约写进被依赖方的规格，引用方只写「依赖 `<module>` 的契约」。
3. 已 `baseline` 的规格不得回头改写既有结论，变更追加到「变更记录」。
4. 归档：建 `archive/` 子目录，把废弃规格移进去，并从上面的清单表移除。
5. 「对应测试」列写 `文件::测试名`（可用 `类::方法` 分级）。升 baseline 后该测试必须真实存在：`check-fast.sh` 会解析这串引用，逐个核对文件与测试名；改文件名或测试名时同回合改规格。
