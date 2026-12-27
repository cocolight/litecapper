# 本地能力：什么入库、什么留本地

> 重能力（外部 skill、MCP、语言工具链、凭证）从本机注入，不进版本库。
> 仓库里只留调用薄壳与判据，实现放本机。

## 判据

| 能力依赖什么 | 放哪 | 理由 |
|---|---|---|
| 纯文本 / grep / git 历史 | 入库：`scripts/check-fast.sh` | 人人可复现，CI 也跑 |
| 语言工具链（lint / 依赖方向 / 覆盖率） | 本机 | 版本、耗时、安装因人而异 |
| 凭证、私有模型、内网服务（MCP） | 本机 | 永不进仓库 |
| 需要判断「写得对不对」 | 本机 + 人 | 机械判定只会造出假信心 |

仓库里只放零依赖、只编排的流程型 skill（`.agents/skills/`）；带外部依赖的 skill、MCP 配置、厂商目录（`.claude/`、`.cursor/`）一律留本机。

## 接入点

`.githooks/pre-commit` 与 `.githooks/pre-push` 是入库的薄壳：先跑仓库内断言，再按存在性调用本机脚本。

```text
本机目录（默认 $HOME/.config/ai-hooks，可用 AI_HOOKS_DIR 覆盖）
  common.sh        两个事件都先跑（放通用 helper）
  pre-commit.sh    提交前：快，目标几秒内
  pre-push.sh      推送前：重活（覆盖率、依赖方向、语言 lint 等）

调用顺序：common → 事件名；文件不存在就跳过。
关闭一次：AI_HOOKS_DISABLE=1 git push
```

## 本机脚本契约

1. 工作目录是仓库根；不看 git 传入的参数与 stdin。
2. 只读：不得修改、暂存或生成仓库里的文件。
3. 非交互：不等待输入。
4. 退出码 0 放行，非 0 阻断；失败原因写 stderr。
5. 工具缺失时不许静默通过：要么阻断，要么打印「未验证」后放行 —— 二选一并写明。
6. 只能比仓库内断言更严，不能补位：CI 只跑仓库内断言，别人机器上没有你的脚本。

### Rust 暂存检查

本仓库的 Rust edition 是 2024。`pre-commit.sh` 直接调用 `rustfmt` 时必须显式传 `--edition 2024`；直接调用不会读取 `Cargo.toml` 的 `edition`，缺省按 Rust 2015 解析，会误报 let chains。`cargo fmt --check` 会读取清单配置，可用于全量复核。

## 参考形态（实现不入库）

- 覆盖率闸：`~/.config/ai-hooks/pre-push.sh` 读 `.agents/specs/*.md`，对 `baseline` 模块取「代码位置」，
  用项目自己的测试跑覆盖率，单文件低于 `COVERAGE_MIN`（默认 80）即阻断；未支持的语言显式报「未验证」。
- 依赖方向 / 语言 lint：同一位置挂项目所用语言的 lint 与依赖方向检查，缺工具链时按第 5 条处理。

换技术栈照契约另写一份即可，不要把实现提交进仓库。
