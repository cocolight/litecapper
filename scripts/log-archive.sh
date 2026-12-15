#!/bin/sh
# log-archive.sh — 把某个已 baseline 模块的 vibe 日志合并归档
#
# 为什么做：logs/ 是全仓库唯一会无限增长的目录。模块一旦 baseline，
# 逐轮日志的使命就结束了 —— 规格与 ADR 已经接管「为什么这么定」，
# 剩下的中间改动对后来者是噪音。合并成一份「日期 · 目标 · 结论」即可。
#
# 只在 baseline 状态执行：draft 阶段的日志还在被用来提炼规格，不能动。
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
cd "$ROOT"

usage() {
  cat <<'EOF'
用法: log-archive.sh <module>

把 logs/*-<module>-*.md 合并为 logs/archive/<module>.md 并删除原始分文件。
只对 .agents/specs/<module>.md 状态为 baseline 的模块执行。

原始全文不会消失：它在上一次提交的 git 历史里，归档文件头写明合并时的提交。
原始分文件须已被 git 跟踪且没有未提交改动，否则拒绝归档（先提交再删）。
EOF
}

MODULE=""
for arg in "$@"; do
  case "$arg" in
    -h|--help) usage; exit 0 ;;
    -*) printf '错误：未知参数 %s\n' "$arg" >&2; exit 2 ;;
    *)
      [ -z "$MODULE" ] || { printf '错误：只接受一个模块名\n' >&2; exit 2; }
      MODULE=$arg ;;
  esac
done

[ -n "$MODULE" ] || { usage >&2; exit 2; }
case "$MODULE" in
  *[!a-z0-9-]*) printf '错误：模块名只能用小写字母、数字、连字符：%s\n' "$MODULE" >&2; exit 2 ;;
esac

SPEC=".agents/specs/$MODULE.md"
if [ ! -f "$SPEC" ]; then
  printf '错误：没有 %s。模块还没建档，日志仍是活跃素材，不能归档。\n' "$SPEC" >&2
  exit 3
fi

st=$(grep -m1 '^- 模块状态：' "$SPEC" | sed 's/^- 模块状态： *//' | tr -d ' ') || st=""
if [ "$st" != "baseline" ]; then
  printf "错误：%s 当前状态是 '%s'，只有 baseline 模块才归档日志。\n" "$SPEC" "$st" >&2
  printf '      draft 阶段的日志仍在用于提炼规格，先升 baseline 再归档。\n' >&2
  exit 3
fi

n=0
for f in logs/*-"$MODULE"-*.md; do
  [ -f "$f" ] || continue
  n=$((n + 1))
done

if [ "$n" -eq 0 ]; then
  printf '没有需要归档的 %s 日志（logs/*-%s-*.md）。\n' "$MODULE" "$MODULE"
  exit 0
fi

# 归档会删除原始分文件，原文只能靠 git 历史找回：
# 不在 git 仓库里、未跟踪或有未提交改动的日志，删除即永久丢失，必须先提交。
if ! git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  printf '错误：当前目录不是 git 仓库，删除原日志后无法恢复，拒绝归档。\n' >&2
  exit 5
fi
dirty=""
for f in logs/*-"$MODULE"-*.md; do
  [ -f "$f" ] || continue
  if ! git ls-files --error-unmatch -- "$f" >/dev/null 2>&1; then
    dirty="$dirty
$f（未纳入 git 跟踪）"
  elif ! git diff --quiet HEAD -- "$f" 2>/dev/null; then
    dirty="$dirty
$f（有未提交改动）"
  fi
done
if [ -n "$dirty" ]; then
  printf '错误：以下日志尚未提交，归档删除后无法从 git 历史找回，先提交再归档：%s\n' "$dirty" >&2
  exit 5
fi

mkdir -p logs/archive
OUT="logs/archive/$MODULE.md"
if [ -e "$OUT" ]; then
  printf '错误：%s 已存在。归档只做一次，避免覆盖已有的合并记录。\n' "$OUT" >&2
  exit 4
fi

SHA=$(git rev-parse --short HEAD 2>/dev/null || printf 'unknown')
TODAY=$(date +%Y-%m-%d)

# 先写同目录临时文件再 mv：中断或写入失败不会留下半成品归档文件，
# 否则半成品已存在，下次重跑会被「归档已存在」挡住。
TMP_OUT="$OUT.tmp.$$"
cleanup_tmp() { rm -f "$TMP_OUT"; }
trap cleanup_tmp 0
trap 'exit 129' 1
trap 'exit 130' 2
trap 'exit 143' 15

{
  printf '%s\n' "# 归档：$MODULE 的 vibe 日志"
  printf '\n'
  printf '%s\n' "- 合并日期：$TODAY"
  printf '%s\n' "- 合并时提交：$SHA"
  printf '%s\n' "- 来源：$n 条逐轮日志（已合并，原始分文件已删除，全文见 git 历史中 $SHA 之前的提交）"
  printf '\n'
  printf '%s\n' "每轮只保留目标与结论。中间改动与取巧手段的结论已进入 \`.agents/specs/$MODULE.md\` 的「非目标」。"
  printf '\n'
  printf '%s\n' '---'
  printf '\n'
  # 直接遍历 glob：文件名含空格也不会被拆词
  for f in logs/*-"$MODULE"-*.md; do
    [ -f "$f" ] || continue
    d=$(basename "$f" | cut -c1-10)
    g=$(awk '/^## 目标/ { insec = 1; next } /^## / { insec = 0 } insec && NF { print; exit }' "$f")
    c=$(awk '/^## 结论/ { insec = 1; next } /^## / { insec = 0 } insec && NF { print; exit }' "$f")
    printf '%s\n' "### $d"
    printf '\n'
    printf '%s\n' "- 目标：${g:-（未记录）}"
    printf '%s\n' "- 结论：${c:-（未记录）}"
    printf '\n'
  done
} > "$TMP_OUT"
mv "$TMP_OUT" "$OUT"

for f in logs/*-"$MODULE"-*.md; do
  [ -f "$f" ] || continue
  rm -f "$f"
done

printf '✓ 已合并 %s 条日志到 %s，原始分文件已删除（全文见 git 历史 %s）\n' "$n" "$OUT" "$SHA"
printf '  归档结果尚未提交：请 git add 后提交；原日志仍可从 %s 取回。\n' "$SHA"
