#!/bin/sh
# check-ready.sh — 项目就绪检查
#
# 与 check-fast.sh 分工：
#   check-fast  管结构契约，项目任何时候都必须过（规格四节、日志格式、路由表…）
#   check-ready 管「这个项目是否已配置完成」，骨架刚生成时必然不过
#
# 为什么单独一个脚本：新项目第一天就该能提交（结构没问题），
# 但不该让人误以为已经能跑测试。两者混在一起会逼人用 --no-verify。
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
cd "$ROOT"

fail=0
bad() { printf '  ✗ %s\n' "$1"; fail=1; }
ok() { printf '  ✓ %s\n' "$1"; }

# 1. AGENTS.md §2 命令表与 §8 坐标表的待填项
if [ -f AGENTS.md ]; then
  n=$(grep -c '（待填' AGENTS.md 2>/dev/null || true)
  n=${n:-0}
  if [ "$n" -eq 0 ]; then
    ok "AGENTS.md 无待填项"
  else
    bad "AGENTS.md 仍有 $n 处「（待填）」：§2 命令表与 §8 坐标表须填实"
  fi
fi

# 2. CI 是否已填实：判占位正文，不判 step 名。
#    只认 step 名的话，把「安装依赖（未就绪）」改成「安装依赖」就能骗过检查，
#    而 step 里仍是 exit 1。占位正文里那句「尚未填实」是唯一可靠的锚点。
if [ -f .github/workflows/build.yml ]; then
  if grep -q '尚未填实' .github/workflows/build.yml; then
    bad "build.yml 仍是未就绪状态：「安装依赖」step 仍是占位（正文含「尚未填实」，会 exit 1）"
  else
    ok "build.yml 已填实"
  fi
fi

# 3. 有测试文件却没填 test-cmd：check-all 会判失败，这里提前说清原因
has_tests=$(find tests -type f ! -name '.gitkeep' 2>/dev/null | head -1)
if [ -n "$has_tests" ]; then
  t=$(sed -e 's/#.*$//' .agents/test-cmd 2>/dev/null | tr -d '[:space:]')
  if [ -n "${t:-}" ]; then
    ok ".agents/test-cmd 已配置测试命令"
  else
    bad "tests/ 下有测试文件，但 .agents/test-cmd 未填命令：check-all 会判失败"
  fi
fi

# 4. README 的 TODO 占位
if [ -f README.md ]; then
  n=$(grep -c 'TODO' README.md 2>/dev/null || true)
  n=${n:-0}
  if [ "$n" -eq 0 ]; then
    ok "README.md 无 TODO 残留"
  else
    bad "README.md 仍有 $n 处 TODO（安装 / 运行 / 测试命令）"
  fi
fi

# 5. ROADMAP 是否还是模板占位行
if [ -f ROADMAP.md ]; then
  if grep -q '（第一个功能）' ROADMAP.md; then
    bad "ROADMAP.md 仍是模板占位行：写首批功能，验收标准须可判定"
  else
    ok "ROADMAP.md 已填首批功能"
  fi
fi

# 6. 依赖许可证记录是否还是示例行
if [ -f THIRD-PARTY.md ]; then
  if grep -q '| （示例）' THIRD-PARTY.md; then
    bad "THIRD-PARTY.md 仍是示例行：按实际直接依赖登记，无依赖则清空该行"
  else
    ok "THIRD-PARTY.md 已登记"
  fi
fi

if [ "$fail" -ne 0 ]; then
  printf '\n项目未就绪：以上未完成前，AI 不得声称「已跑过测试 / 检查」，验证结论须标注「未验证」。\n' >&2
  exit 1
fi
printf '\n项目已就绪。\n'
