#!/usr/bin/env bash
# ROADMAP #27：在 release 构建上测量预览、输出准备和历史的墙钟时间与 Rust 堆分配。
# 用法：./scripts/perf-baseline.sh [> benchmarks/baseline-27.md]
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd -P)
cd "$root"

printf '# 性能与内存基线（ROADMAP #27）\n\n'
printf '> 由 `./scripts/perf-baseline.sh` 自动生成。墙钟数据用于同机前后对照，不是 CI 门禁，也不是用户感知延迟 SLA。\n\n'
printf '## 测量环境\n\n'
printf -- '- 生成时间：%s\n' "$(date '+%Y-%m-%d %H:%M:%S %z')"
printf -- '- 工具链：`%s`\n' "$(rustc --version)"
printf -- '- 源码版本：`%s`%s\n' "$(git rev-parse --short HEAD)" "$(if [ -n "$(git status --porcelain --untracked-files=no)" ]; then printf '（含未提交改动）'; else printf '（工作区干净）'; fi)"
printf -- '- 构建命令：`cargo run --release --quiet --example perf_baseline`\n\n'
cargo run --release --quiet --example perf_baseline -- "$@"