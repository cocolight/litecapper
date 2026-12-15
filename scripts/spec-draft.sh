#!/bin/sh
# spec-draft.sh — 从现有代码与探索日志生成规格草稿
#
# 定位：把「反向规格化」里最费手的搬运工作自动化，判断部分留给人。
#   做：汇编日志的目标、抽取代码里的定义行、找出相关测试、定位日志里的取巧手段
#   不做：写目标、定非目标、编验收用例、升 baseline、改 specs/README.md
#
# 探测规则取自 .agents/spec-draft.conf（找代码位置、抽符号、认测试），
# 换技术栈改那份配置，不改本脚本。输出状态固定为 draft —— 升 baseline 是人工确认动作。
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
cd "$ROOT"

usage() {
  cat <<'EOF'
用法: spec-draft.sh [--code <代码文件或目录>] [--logs <日志目录>] <module>

  --code   模块的代码位置，默认按 .agents/spec-draft.conf 的 path_candidates 查找
  --logs   探索日志目录，默认 logs
  -h       显示本帮助

例: ./scripts/spec-draft.sh <module> [--code <代码位置>]
EOF
}

CODE=""
LOGS="logs"
MODULE=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --code)
      [ "$#" -ge 2 ] || { echo "错误：--code 需要一个路径" >&2; exit 2; }
      CODE=$2; shift 2 ;;
    --code=*) CODE=${1#--code=}; shift ;;
    --logs)
      [ "$#" -ge 2 ] || { echo "错误：--logs 需要一个目录" >&2; exit 2; }
      LOGS=$2; shift 2 ;;
    --logs=*) LOGS=${1#--logs=}; shift ;;
    -h|--help) usage; exit 0 ;;
    -*) echo "错误：未知参数 '$1'" >&2; usage >&2; exit 2 ;;
    *) MODULE=$1; shift ;;
  esac
done

[ -n "$MODULE" ] || { usage >&2; exit 2; }

# 模块名同时用作文件名，只允许安全字符
case "$MODULE" in
  *[!a-z0-9-]*)
    echo "错误：模块名只能用小写字母、数字、连字符：'$MODULE'" >&2
    exit 2 ;;
esac

CONF=.agents/spec-draft.conf
if [ ! -f "$CONF" ]; then
  echo "错误：缺少 $CONF（探测规则）。它由模板提供，负责找代码位置、抽符号、认测试。" >&2
  echo "      从模板仓库取回该文件，或补齐 path_candidates / symbol_re / test_re / test_block_prefix。" >&2
  exit 2
fi

# 读配置：key=值，等号后整行即值。脚本不内置任何语言默认值 —— 缺值直接报错，
# 不允许悄悄生成空草稿。
conf_get() {
  sed -n "s/^$1=//p" "$CONF" 2>/dev/null | head -1 | tr -d '\r'
}
PATH_CANDIDATES=$(conf_get path_candidates)
SYMBOL_RE=$(conf_get symbol_re)
TEST_RE=$(conf_get test_re)
TEST_BLOCK_PREFIX=$(conf_get test_block_prefix)
missing=""
[ -n "$PATH_CANDIDATES" ] || missing="$missing path_candidates"
[ -n "$SYMBOL_RE" ] || missing="$missing symbol_re"
[ -n "$TEST_RE" ] || missing="$missing test_re"
if [ -n "$missing" ]; then
  echo "错误：$CONF 缺值：$missing" >&2
  echo "      这些是探测规则，按项目技术栈填写后再跑（写法见模板仓库 example/ 的 .agents/spec-draft.conf）。" >&2
  exit 2
fi

SPEC=".agents/specs/$MODULE.md"
if [ -e "$SPEC" ]; then
  echo "错误：$SPEC 已存在，拒绝覆盖。" >&2
  echo "      已 baseline 的规格不得被脚本改写；确需重写请先手工移走或归档到 .agents/specs/archive/。" >&2
  exit 3
fi

mkdir -p .agents/specs

# ---- 代码位置：未指定时按配置里的候选顺序找第一个存在的 ----
if [ -z "$CODE" ]; then
  # 候选按空格分隔，%s 替换为模块名
  # shellcheck disable=SC2086
  for cand in $PATH_CANDIDATES; do
    path=$(printf '%s' "$cand" | sed "s|%s|$MODULE|g")
    if [ -e "$path" ]; then CODE=$path; break; fi
  done
fi

# ---- 素材：日志里的目标与取巧手段 ----
GOALS=""
TAKEOFFS=""
LOGN=0
LOGNOTE=""
if [ -d "$LOGS" ]; then
  for f in "$LOGS"/*-"$MODULE"-*.md; do
    [ -f "$f" ] || continue
    LOGN=$((LOGN + 1))
    g=$(awk '/^## 目标/ { insec = 1; next } /^## / { insec = 0 } insec && NF { print; exit }' "$f")
    if [ -n "$g" ]; then
      if [ -n "$GOALS" ]; then GOALS="$GOALS
- $f：$g"
      else GOALS="- $f：$g"; fi
    fi
    t=$(grep -E '取巧|硬编码|临时|写死' "$f" 2>/dev/null | sed 's/^[[:space:]]*/- /' | head -3 || true)
    if [ -n "$t" ]; then
      if [ -n "$TAKEOFFS" ]; then TAKEOFFS="$TAKEOFFS
$t"
      else TAKEOFFS="$t"; fi
    fi
  done
fi
if [ "$LOGN" -eq 0 ]; then
  LOGNOTE="没有找到 $MODULE 的探索日志（$LOGS/*-$MODULE-*.md）。
反向提炼将缺少「为什么这么定」的依据：先补记日志，或直接在下方手写。"
fi

# ---- 素材：代码里的公开符号（机械抽取，是否算契约由人判断）----
# 命中 test_block_prefix 之后的行不再算候选：内联测试不是对外契约。
# 用字面前缀而不是正则，避免前缀里的方括号被当成字符类。
scan_syms() {
  awk -v sym="$SYMBOL_RE" -v blk="$TEST_BLOCK_PREFIX" '
    FNR == 1 { drop = 0 }
    { line = $0; sub(/^[ \t]*/, "", line) }
    blk != "" && index(line, blk) == 1 { drop = 1 }
    !drop && $0 ~ sym { printf "%d:%s\n", FNR, $0 }
  ' "$1"
}
SYMS=""
if [ -n "$CODE" ] && [ -e "$CODE" ]; then
  if [ -d "$CODE" ]; then
    SYMS=$(find "$CODE" -type f -not -path '*/.git/*' | sort | while IFS= read -r f; do
             scan_syms "$f" | sed "s|^|$f:|"
           done | head -20)
  else
    SYMS=$(scan_syms "$CODE" | head -20)
  fi
  [ -n "$SYMS" ] || SYMS="（未抽取到函数 / 类定义。可能是模块尚未成形，或 spec-draft.conf 的 symbol_re 与语言不符。）"
else
  SYMS="（未指定代码位置，也没有按 spec-draft.conf 找到同名模块。用 --code 指定后重跑，或手工填写。）"
fi

# ---- 素材：tests/ 下与模块相关的测试 ----
if [ -d tests ]; then
  TESTHITS=$(grep -rnE "$TEST_RE" tests 2>/dev/null | grep -i -- "$MODULE" | head -20 || true)
else
  TESTHITS=""
fi
if [ -n "$TESTHITS" ]; then
  TESTSRC=$TESTHITS
else
  TESTSRC="（tests/ 下没有找到与 $MODULE 相关的测试。没有测试意味着行为尚未被验证，
此时提炼出的验收用例只能靠人工判定，不能升 baseline。）"
fi

TODAY=$(date +%Y-%m-%d)
CODEPATH=${CODE:-（待人工确认）}
# 反引号写成八进制转义：单引号里直接写会被 shellcheck 判为命令替换（SC2016）
BT=$(printf '\140')

# ---- 写草稿 ----
# 先写同目录临时文件再 mv：中途失败或中断不会留下半成品 —— 否则半成品已存在，
# 下次重跑会被「拒绝覆盖」挡住。trap 兜底清理临时文件。
TMP="$SPEC.tmp.$$"
cleanup_tmp() { rm -f "$TMP"; }
trap cleanup_tmp 0
trap 'exit 129' 1
trap 'exit 130' 2
trap 'exit 143' 15
{
  printf '%s\n' "# 规格：$MODULE"
  printf '\n'
  printf '%s\n' "- 模块状态：draft"
  printf '%s\n' "- 代码位置：$CODEPATH"
  printf '%s\n' '- 基线版本：（升 baseline 时填当前 commit 短哈希或 tag；draft 阶段留空）'
  printf '%s\n' '- 一句话职责：（待人工确认）'
  printf '\n'
  printf '%s\n' "> 本文件由 ${BT}scripts/spec-draft.sh${BT} 从现有代码与 ${BT}logs/${BT} 机械搬运生成，**只是草稿**。"
  printf '%s\n' '> 脚本不做判断：没有写目标、没有定非目标、没有编验收用例。'
  printf '%s\n' '> 所有「（待人工确认）」必须人工填实；「非目标」为空或验收用例无法判定的草稿不得升 baseline。'
  printf '\n'
  printf '%s\n' '## 目标'
  printf '\n'
  if [ -n "$LOGNOTE" ]; then
    printf '%s\n' "$LOGNOTE"
    printf '\n'
  else
    printf '%s\n' "以下是 $LOGN 条探索日志里记录的目标，按时间顺序。收敛成 2—4 条可验证的目标，删掉已被推翻的："
    printf '%s\n' "$GOALS"
    printf '\n'
  fi
  printf '%s\n' '（待人工收敛）'
  printf '\n'
  printf '%s\n' '## 非目标'
  printf '\n'
  printf '%s\n' '（待人工确认。这一节比目标更重要：vibe 阶段默认跳过的东西，不写出来就会被 AI 脑补。）'
  printf '\n'
  if [ -n "$TAKEOFFS" ]; then
    printf '%s\n' '日志里记录的取巧手段，是最可能的非目标来源：'
    printf '\n'
    printf '%s\n' "$TAKEOFFS"
    printf '\n'
  else
    printf '%s\n' '（日志里没有找到取巧 / 硬编码 / 临时手段的记录。如果确实有，先补记日志。）'
    printf '\n'
  fi
  printf '%s\n' '- （待人工确认）'
  printf '\n'
  printf '%s\n' '## 契约'
  printf '\n'
  printf '%s\n' '从代码中机械抽取到的定义（哪些算对外契约由人判断，内部实现不算）：'
  printf '\n'
  printf '%s\n' '```'
  printf '%s\n' "$SYMS"
  printf '%s\n' '```'
  printf '\n'
  printf '%s\n' '| 项 | 约定 |'
  printf '%s\n' '|---|---|'
  printf '%s\n' '| 输入 | （待人工确认） |'
  printf '%s\n' '| 输出 | （待人工确认） |'
  printf '%s\n' '| 异常 | （待人工确认） |'
  printf '%s\n' '| 不变式 | （待人工确认） |'
  printf '\n'
  printf '%s\n' '## 正常流程'
  printf '\n'
  printf '%s\n' '1. （待人工确认：主流程一步一个动作）'
  printf '\n'
  printf '%s\n' '## 边界与异常'
  printf '\n'
  printf '%s\n' '| 场景 | 期望行为 |'
  printf '%s\n' '|---|---|'
  printf '%s\n' '| （待人工确认） | |'
  printf '\n'
  printf '%s\n' '## 验收用例'
  printf '\n'
  printf '%s\n' 'tests/ 下机械抽取到的相关测试（用来反推用例；一条用例对应一个测试）：'
  printf '\n'
  printf '%s\n' '```'
  printf '%s\n' "$TESTSRC"
  printf '%s\n' '```'
  printf '\n'
  printf '%s\n' '| 编号 | 条件 | 期望 | 对应测试 |'
  printf '%s\n' '|---|---|---|---|'
  printf '%s\n' '| AC-1 | （待人工确认） | （可观察结果） | |'
  printf '\n'
  printf '%s\n' '## 变更记录'
  printf '\n'
  printf '%s\n' '| 日期 | 变更 | 原因 |'
  printf '%s\n' '|---|---|---|'
  printf '%s\n' "| $TODAY | 由 spec-draft.sh 生成草稿 | 从现有代码与探索日志反向提炼 |"
} > "$TMP"
mv "$TMP" "$SPEC"

printf '✓ 已生成草稿：%s（状态 draft，%s 条日志素材）\n' "$SPEC" "$LOGN"
cat <<EOF

下一步（脚本不做，必须人工）：
  1. 填实所有「（待人工确认）」，重点是「非目标」
  2. 在 .agents/specs/README.md 的模块清单加一行（脚本不代改清单）
  3. 每条验收用例都能判定、且能指到具体测试后，才把状态改成 baseline
  4. 改完跑 ./scripts/check-all.sh
EOF
