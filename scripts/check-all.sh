#!/bin/sh
# check-all.sh — 一条命令跑完所有能自动跑的检查。
#
# 与 CI 跑的是同一份脚本：本地绿 == CI 绿。退出码 0 表示全过。
# 不需要 AI、不需要网络：只要有 sh 与项目运行时就能跑。
#
# 用法: ./scripts/check-all.sh [--ready]
#   --ready  额外跑就绪检查（一次性用，不必每次跑）

set -u

root=$(cd "$(dirname "$0")/.." && pwd -P)
cd "$root" || exit 1

want_ready=0
for a in "$@"; do
  case "$a" in
    --ready) want_ready=1 ;;
    -h|--help)
      printf '用法: check-all.sh [--ready]\n\n'
      printf '  依次跑：结构门禁 → 项目测试 → Lint；--ready 追加就绪检查。\n'
      printf '  测试与 Lint 命令分别取自 .agents/test-cmd、.agents/lint-cmd（各填一行）。\n'
      exit 0 ;;
    *)
      printf '未知参数：%s（--help 看用法）\n' "$a" >&2
      exit 2 ;;
  esac
done

fail=0
step=0
banner() {
  step=$((step + 1))
  printf '\n[%s] %s\n' "$step" "$1"
}

# 读配置文件里的第一条有效命令：允许 # 注释与空行，其余整行即命令
read_cmd() {
  [ -f "$1" ] || return 0
  sed -e 's/#.*$//' "$1" 2>/dev/null \
    | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' \
    | grep -v '^$' | head -1
}

banner "结构门禁"
if ./scripts/check-fast.sh; then :; else fail=1; fi

banner "项目测试"
test_cmd=$(read_cmd .agents/test-cmd)
has_tests=$(find tests -type f ! -name '.gitkeep' 2>/dev/null | head -1)
if [ -n "$test_cmd" ]; then
  printf '  命令：%s\n' "$test_cmd"
  if sh -c "$test_cmd"; then
    printf '  ✓ 测试通过\n'
  else
    printf '  ✗ 测试失败\n'
    fail=1
  fi
elif [ -n "$has_tests" ]; then
  printf '  ✗ tests/ 下有测试文件，但 .agents/test-cmd 里没有命令\n'
  printf '    在 .agents/test-cmd 里填一行项目自己的测试命令\n'
  printf '    不能因为没配命令就当测试通过了 —— 那是假绿。\n'
  fail=1
else
  printf '  · 没有测试文件，跳过（不算通过，只是目前没有东西可跑）\n'
fi

banner "Lint 与格式"
lint_cmd=$(read_cmd .agents/lint-cmd)
if [ -n "$lint_cmd" ]; then
  printf '  命令：%s\n' "$lint_cmd"
  if sh -c "$lint_cmd"; then
    printf '  ✓ Lint 通过\n'
  else
    printf '  ✗ Lint 未通过\n'
    fail=1
  fi
else
  printf '  · .agents/lint-cmd 为空，跳过\n'
fi

if [ "$want_ready" -eq 1 ]; then
  banner "就绪检查"
  if ./scripts/check-ready.sh; then :; else fail=1; fi
fi

printf '\n'
if [ "$fail" -ne 0 ]; then
  printf 'check-all 未通过：处理上面标 ✗ 的项后重跑。\n' >&2
  exit 1
fi
printf 'check-all 全部通过。\n'
