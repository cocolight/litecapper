#!/bin/sh
# context-budget.sh — 算一次任务的最小读取集与行数
#
# 目的：防止「把整个仓库读进上下文」。上下文是预算，不是仓库。
# 文档都写对了，读错范围一样会漂移。
#
# 用法: ./scripts/context-budget.sh <module> [预算行数，默认 400]
# 退出码: 0 正常；1 超出预算（仅提示，不阻断）；2 参数错误
set -eu

root=$(cd "$(dirname "$0")/.." && pwd -P)
cd "$root"

usage() {
  printf '用法: context-budget.sh <module> [预算行数]\n\n'
  printf '示例: ./scripts/context-budget.sh summary\n'
  printf '      ./scripts/context-budget.sh summary 250\n'
}

if [ $# -lt 1 ] || [ "$1" = "-h" ] || [ "$1" = "--help" ]; then
  usage
  exit 2
fi

module=$1
budget=${2:-400}

case "$module" in
  *[!a-z0-9-]*)
    printf '错误：模块名只允许小写字母、数字、连字符：%s\n' "$module" >&2
    exit 2 ;;
esac

case "$budget" in
  ''|0|*[!0-9]*) printf '错误：预算行数须为正整数：%s\n' "$budget" >&2; exit 2 ;;
esac

lines() { [ -f "$1" ] && wc -l < "$1" | tr -d ' ' || printf '0'; }
count() { [ -d "$1" ] && find "$1" -name '*.md' 2>/dev/null | wc -l | tr -d ' ' || printf '0'; }
total_lines() {
  [ -d "$1" ] || { printf '0'; return; }
  find "$1" -name '*.md' -exec cat {} + 2>/dev/null | wc -l | tr -d ' '
}

# AGENTS.md 里只有 §2 常用命令、§3 工作流、§4 红线 是改代码时要看的
agents_core=0
if [ -f AGENTS.md ]; then
  agents_core=$(awk '/^## 2\./{f=1} /^## 5\./{f=0} f' AGENTS.md | wc -l | tr -d ' ')
fi
spec=".agents/specs/$module.md"
dod=".agents/definition-of-done.md"

printf '模块 %s\n' "$module"
if [ -f "$spec" ]; then
  st=$(grep -m1 '^- 模块状态：' "$spec" | sed 's/^- 模块状态： *//' | tr -d ' ')
  printf '阶段 %s（来自 %s）\n\n' "${st:-未标注}" "$spec"
else
  printf '阶段 vibe（无规格文件：直接改代码，有结论就记 logs/）\n\n'
fi

# 列宽只用固定宽度的数字列：中文在终端占两格，按字符数对齐必然错位，
# 所以把行数放行首，标题与说明左对齐跟在后面。
must=$((agents_core + $(lines "$spec") + $(lines "$dod")))
printf '【必读】合计 %s 行\n' "$must"
printf '  %5s  %-28s  %s\n' "$agents_core" "AGENTS.md" "（§2-§4：常用命令 / 工作流 / 红线）"
[ -f "$spec" ] && printf '  %5s  %-28s  %s\n' "$(lines "$spec")" "$spec" "（该模块规格）"
printf '  %5s  %-28s  %s\n' "$(lines "$dod")" "$dod" "（算不算做完）"

printf '\n【按需】命中触发条件才读，否则跳过\n'
printf '  %5s  %-28s  %s\n' "$(lines .agents/architecture.md)" ".agents/architecture.md" "新增目录 / 跨层调用 / 加新模块时"
printf '  %5s  %-28s  %s\n' "$(lines .agents/workflow.md)" ".agents/workflow.md" "不确定模块处在哪个阶段时"
printf '  %5s  %-28s  %s\n' "$(lines .agents/adr/README.md)" ".agents/adr/README.md" "想引入新方案时，先看否决方向表"

others_n=0
others_l=0
for f in .agents/specs/*.md; do
  [ -f "$f" ] || continue
  case "$(basename "$f")" in
    "$module.md"|README.md|template.md) continue ;;
  esac
  others_n=$((others_n + 1))
  others_l=$((others_l + $(lines "$f")))
done

printf '\n【别读】这些读了只会挤掉代码上下文\n'
printf '  %5s 篇 %5s 行  其他模块规格（改别的模块时才读）\n' "$others_n" "$others_l"
printf '  %5s 篇 %5s 行  logs/archive/（查证历史时用 grep 定位单条）\n' "$(count logs/archive)" "$(total_lines logs/archive)"
printf '  %5s 篇            ADR 正文（先看 adr/README.md 汇总表命中没有）\n' "$(count .agents/adr)"
printf '  %5s 行           CHANGELOG.md（发版前才看）\n' "$(lines CHANGELOG.md)"

printf '\n必读合计 %s 行 / 预算 %s 行' "$must" "$budget"
if [ "$must" -gt "$budget" ]; then
  printf '　—— 超了。先 grep 定位再读片段，别整篇读。\n'
  exit 1
fi
printf '　—— 在预算内。\n'
