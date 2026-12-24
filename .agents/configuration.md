# 仓库与项目配置说明

本文面向**由本模板生成的项目**，说明代码之外还需要配置什么：环境、Git、行尾与权限、CI、分支保护、依赖安全、文档站。
AI 的行为规则见 [AGENTS.md](../AGENTS.md)。

## 1. 环境要求

| 组件 | 要求 | 说明 |
|------|------|------|
| Git | ≥ 2.28 | 需要 `git init -b`、`git branch -m` |
| Shell | POSIX `sh` | 仓库内脚本用 `#!/bin/sh`；Windows 下请用 Git Bash |
| 编码 / 行尾 | UTF-8 / LF | 由 `.gitattributes` 强制，见 §2「行尾」 |

Windows 说明：所有示例命令均可在 Git Bash 下执行；传入 `C:\...` 形式路径时脚本会调用 `cygpath` 转换（Git for Windows 自带）。

## 2. Git 配置

### 默认分支

`main` 或 `master`，两者模板都支持：`build.yml` 的 push 触发同时监听这两个分支名，本文其余地方的「默认分支」都指你仓库的实际设置。新项目用什么名字由生成时的 `--branch` 决定，不必事后改名。

已有仓库改名（`master` → `main`，反向同理）：

```bash
git branch -m master main
git push -u origin main
```

推送后在 GitHub 的 Settings → General → Default branch 把默认分支切过去，再按 §4.2 配分支保护。

### 提交署名（仓库级）

只影响当前仓库，不改动全局配置：

```bash
git config user.name  "your-name"
git config user.email "you@example.com"
```

### 行尾（最容易踩的坑）

仓库自带 `.gitattributes`，**库内一律以 LF 存储，且它会覆盖你全局的 `core.autocrlf=true`** —— 这是为了防止 shell 脚本在 Windows 检出后变成 CRLF（表现为 `#!/bin/sh^M: bad interpreter`）。

验证某个文件的实际规则：

```bash
git check-attr eol -- scripts/your-script.sh   # 期望输出: eol: lf
```

若克隆后文件已被转成 CRLF，重新归一化：

```bash
git add --renormalize .
git commit -m "chore: normalize line endings"
```

### 文件权限位

shell 脚本在索引中必须是 `100755`，否则 Linux / macOS 上 `./scripts/x.sh` 会报 `Permission denied`（Windows 上看不出来，因为 `core.filemode=false`）。

```bash
git ls-files -s scripts/                       # 期望: 100755 ...
git update-index --chmod=+x scripts/x.sh       # 修复
```

## 3. 目录约定

完整目录结构见 [`architecture.md`](architecture.md) §1；本文件只补充其中未列出的配置与钩子目录：

| 路径 | 用途 |
|------|------|
| `.githooks/` | 本地 git 钩子（`pre-commit` 门禁、`pre-push` 只挂本机增强），clone 后执行一次 `git config core.hooksPath .githooks` |
| `.github/workflows/` | CI 工作流 |

## 4. 检查与 CI

### 4.1 本地门禁（脚本分工）

六个脚本职责不同，不要混用：

| 脚本 | 管什么 | 什么时候必须过 |
|---|---|---|
| `./scripts/check-all.sh` | 门禁 + 测试 + Lint 一条命令跑完，与 CI 同源 | 提交前、排查 CI 红时 |
| `./scripts/check-fast.sh` | 结构契约：规格四节、日志三节、模块清单一致、验收用例指向的测试存在、路由表、命令引用、探测配置、skill 契约 | 每次提交（钩子自动跑）；加 `--root <目录>` 可检查别的目录 |
| `./scripts/check-ready.sh` | 项目是否已配置完成：待填项、CI 三步、README TODO、ROADMAP 占位、示例表 | 骨架填实后、发版前 |
| `./scripts/spec-draft.sh` | 生成规格草稿：只搬运素材，不写判断、不动 baseline | 需要新建规格时 |
| `./scripts/log-archive.sh` | 合并已 baseline 模块的 vibe 日志并删除分文件 | 模块升 baseline 时 |
| `./scripts/context-budget.sh` | 算一次任务的最小读取集与行数，防上下文超量 | 不确定该读哪些文档时 |

测试与 Lint 的命令各写在 `.agents/test-cmd`、`.agents/lint-cmd`（一行，`#` 开头为注释）。
CI 只调用 `check-all.sh`，不做内联命令：两处写同一份命令迟早会漂移。
`.githooks/` 的两个钩子先跑 `check-fast.sh`，再按存在性调用 `~/.config/ai-hooks/` 下的本机脚本（判据与契约见 `local-tooling.md`）。

`check-fast.sh` 是本地钩子与 CI 共用的唯一结构门禁。断言只增不减，
不得为了让某次提交通过而放宽。它还输出**提示级检查**（带 `⚠`，不阻断提交）：

1. `baseline` 规格里残留「（待人工确认）」—— 填了但没填实。
2. 改动 `src/<module>` 却未同期改动 `.agents/specs/<module>.md`——只对已建档模块检查。
3. 模块已 `baseline` 但 `logs/` 下仍有未归档日志 —— `logs/` 是唯一会无限增长的目录。
4. 单篇 `.agents/*.md` 超过 250 行、模块规格超过 120 行 —— 文档变胖会稀释注意力。
5. `src/` 下出现未在 `architecture.md`「参考实现索引」登记的模块 —— 相似组件各写一套的起点。

可用 `--no-hints` 关闭提示级，但**阻断级断言没有开关**。提示做成不阻断是刻意的：
这些项有误报可能（纯重命名、只改注释），做成硬阻断会训练人绕过门禁。

骨架刚生成时 `check-ready.sh` 必然不过，属正常。`build.yml` 的安装依赖 step 在填实前是**硬失败**，
CI 会红 —— 这是刻意的，占位空转会制造「绿的空壳」，比红更危险。

### 4.2 GitHub Actions

模板生成的项目只带一个工作流：`.github/workflows/build.yml`，其 `test` job 目前是占位（打印一条错误并退出）。**第一步是把它改成真实命令**，否则 CI 每次都是红的。

当前工作流先由 `changes` job 判断改动范围：仅当 `src/`、`tests/`、`Cargo.toml`、`Cargo.lock`、`build.rs` 有改动或推送 `v*` tag 时，才安装工具链并执行完整测试与 `test-windows`；纯文档 / 配置改动只跑 `./scripts/check-fast.sh` 结构门禁，`test-windows` 跳过。`test` 等 job 名称保持不变。

两个测试 job 在 `cargo fetch` 前使用 `Swatinem/rust-cache@v2` 缓存 Cargo 依赖与 `target` 构建产物，缓存键按操作系统、job、Rust 版本与依赖信息区分，Linux 与 Windows 互不共享。只有 `main` 写入缓存，PR 只恢复不保存，避免 PR 缓存占用仓库配额或污染主分支缓存。首次带代码改动的 `main` 推送为冷启动，上传缓存可能比无缓存更慢；之后带代码改动的运行日志应显示缓存恢复成功。GitHub 仓库缓存总量有 10 GB 上限，超出时自动淘汰最旧缓存。

首次推送到 GitHub 后，需要在仓库设置里补齐三步：

1. **启用 Actions**：Settings → Actions → General → Allow all actions and reusable workflows。
2. **收紧权限**：同页 Workflow permissions 选 *Read repository contents*（与 workflow 里的 `permissions: contents: read` 一致）。
3. **设置分支保护**：Settings → Branches → Add branch protection rule，分支名填你的默认分支（`main` 或 `master`），
   - 勾选 *Require a pull request before merging*
   - 勾选 *Require status checks to pass before merging*，搜索并勾选 **`test`**

   ⚠️ required status checks 的名称必须与 workflow 中的 job 名称一致。`build.yml` 的 job id 是 `test` 且未设 `name`，因此在列表里显示为 `test`。若你改了 job 名，这里要同步改。

`build.yml` 的安装依赖 step 在填实前是硬失败，所以骨架刚生成时第一次推送的 CI 一定是红的 —— 这是刻意的：绿的必是「测过」的。

本地检查只需一条命令，且与 `AGENTS.md` §2 保持完全一致：`./scripts/check-all.sh` 依次跑结构门禁 → `.agents/test-cmd` → `.agents/lint-cmd`。

**runner 镜像**：`build.yml` 的 `runs-on` 显式写成 `ubuntu-24.04`，而不是 `ubuntu-latest`。跟随 latest 会在 GitHub
切换镜像时（例如迁移到 Ubuntu 26）让 CI 行为突变——系统依赖的包名可能变化，CI 会在你毫无改动的一天突然变红。
钉住版本后，升级时机由你决定，且升级前可以先在分支上验证。

### 4.3 仓库公开时再补的社区健康文件

上面三步**私有仓库也该做**。此外 GitHub 还推荐一组社区健康文件，用于公开项目接待外部使用者 —— 新项目里**没有**这些，是有意不预置，不是漏了。

| 文件 | 作用 |
|------|------|
| `CODE_OF_CONDUCT.md` | 行为准则（可套官方 Contributor Covenant 正文） |
| `SECURITY.md` | 漏洞报告渠道（同时在 Security 设置里开启私密漏洞报告） |
| `SUPPORT.md` | 求助渠道 |
| `ISSUE_TEMPLATE` | issue 表单 |

**为什么模板不预置**：这几份全都要**项目级信息** —— 举报渠道、求助渠道、赞助账号、issue 字段。预置只会得到一份写着 TODO 的存根，之后还得跟着维护；而对私有仓库它们也没有意义。

**要补时不必手写**：GitHub 在 **Insights → Community Standards**（仓库主页 → Insights → 左栏 Community Standards）会列出还缺哪几项，每项都有 **Add** 按钮，可直接套官方模板新建。该清单只对公开仓库显示。

## 5. 依赖更新与漏洞防护

许可证登记（`../THIRD-PARTY.md`）解决「能不能用」，本节解决「用得安不安全」：要开的开关，以及漏洞出现后怎么响应。

### 平台侧开关

路径：Settings → Code security and analysis。

| 开关 | 作用 | 公开仓库 | 私有仓库 |
|------|------|---------|---------|
| Dependabot alerts | 依赖有已知漏洞时告警 | 免费 | 免费 |
| Dependabot security updates | 自动开 PR 把漏洞依赖升到安全版本 | 免费 | 免费 |
| Dependabot version updates | 定期开 PR 升级过期依赖（需 `dependabot.yml`） | 免费 | 免费 |
| Secret scanning + push protection | 检出并拦截提交 / 推送里的密钥 | 免费 | 需付费方案 |
| Code scanning | 静态安全扫描（默认设置用 CodeQL） | 免费 | 需付费方案 |

Dependabot 三项在所有仓库免费：漏洞告警与自动修复建议无条件开启，版本更新按需。
Secret scanning 与代码扫描在私有仓库要付费方案，按需取舍。版本更新也可用第三方 bot（如 Renovate）替代，与 Dependabot 二选一，同时开会产生重复 PR。

### 漏洞响应约定

- 收到漏洞告警先查 `../THIRD-PARTY.md` 的「是否随分发」列：随分发的优先处理。
- 升级依赖后同步更新该表的「版本」列，登记与实际不符等于没登记。
- 修复记入 `CHANGELOG.md`；已发版的库按 [`releasing.md`](releasing.md) 评估是否发补丁版本。

## 6. 文档站与静态发布

工程文档在 `.agents/`、不在 `docs` 下，所以把 `docs` 直接当发布源时它天然不会被带上。目录边界已经解决了这件事，站点配置里不需要再排除任何东西。

要留意的是反方向：`docs` 里**所有**内容都会被发布，而发布出去的内容**在公网可访问，即使仓库是私有的**。不要把内部草稿、未定稿的运营材料放进 `docs`；需要私有留存的放 `.agents/` 或仓库外。

`.agents/` 是点目录：git 与 GitHub 网页都能浏览、能搜索到，只是静态站生成器与 ripgrep 默认跳过它。协作者可见、不出现在站点上，这正是想要的效果；代价是 AI 用 `grep` 默认搜不到里面的内容，所以 `AGENTS.md` §1 的路由表是唯一可靠的入口。

## 7. 落地配置清单

- [ ] 填写 `AGENTS.md` §2「常用命令」表（AI 依赖它）
- [ ] 执行一次 `git config core.hooksPath .githooks`（否则提交时不跑门禁）
- [ ] 确认 `./scripts/check-all.sh` 通过
- [ ] 把测试与 Lint 命令写进 `.agents/test-cmd`、`.agents/lint-cmd` 各一行
- [ ] 跑一次 `./scripts/check-ready.sh`，各项全绿
- [ ] 填写 `README.md` 的安装 / 运行 / 测试命令
- [ ] 在 `ROADMAP.md` 写入首批功能与**可判定的**验收标准
- [ ] 用真实命令替换 `.github/workflows/build.yml` 的占位步骤
- [ ] 确认 `.gitattributes` 已随仓库提交（库内 LF）
- [ ] 确认 shell 脚本索引模式为 `100755`
- [ ] GitHub：启用 Actions、收紧 Workflow permissions
- [ ] GitHub：为默认分支（`main` 或 `master`）开启分支保护 + required status checks
- [ ] GitHub：开启 Dependabot 漏洞告警与自动修复 —— 见 §5「依赖更新与漏洞防护」
- [ ] （可选，仅仓库要公开时）补齐社区健康文件 —— 见 §4.3「仓库公开时再补的社区健康文件」
- [ ] （可选，仅做文档站时）确认 `docs` 里没有不该公开的内容 —— 见 §6「文档站与静态发布」

## 8. 常见问题

| 现象 | 原因 | 处理 |
|------|------|------|
| `bad interpreter: /bin/sh^M` | 脚本被检出为 CRLF | 见 §2 行尾 |
| `Permission denied: ./scripts/x.sh` | 索引缺可执行位 | 见 §2 文件权限位 |
| CI 里 `git diff --exit-code` 出现大量行尾改动 | 全局 `autocrlf` 与 `.gitattributes` 冲突 | `git add --renormalize .` 后提交 |
| 改了 job 名后 PR 一直卡在 "Expected" | required status checks 名称未同步 | 见 §4.2 第 3 步 |

## 9. 用户设置

应用自身的用户设置登记处；字段与默认值的唯一事实源是 `src/settings/mod.rs`（ADR-0010）。

| 项 | 值 |
|---|---|
| 文件位置 | `%APPDATA%\litecapper\settings.json`（非 Windows 为 `$XDG_CONFIG_HOME/litecapper/settings.json`，缺省 `$HOME/.config/litecapper/settings.json`） |
| 格式 | JSON 对象；字段缺省时取默认值，未知字段忽略 |
| `save_dir` | 字符串或 `null`；空串视为 `null`（使用系统「图片」目录下的 `litecapper`） |
| `hotkey` | 文本如 `Ctrl+Alt+S`，默认 `Ctrl+Alt+S`；需含 Ctrl/Alt/Win 之一，主键限 A-Z、0-9、F1-F12 |
| `copy_to_clipboard` | 布尔，默认 `true`；关闭后导出只写 PNG |
| `autostart` | 布尔，默认 `false`；Windows 写入当前用户注册表 Run 项，非 Windows 仅保存设置值 |
| 损坏回退 | JSON 无法解析或字段类型非法 → 整份回退默认值并在状态栏提示；仅 `hotkey` 非法 → 回退默认快捷键并提示，其他字段保留 |
| 写入方式 | 先写 `settings.json.tmp` 再替换，避免半截配置 |

## 10. 本地测试签名（Windows）

本机自动化测试遇到「打开文件 - 安全警告 / 无法验证发布者」时，用 `scripts/dev-sign.ps1` 处理 `cargo build` 产出的 exe：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/dev-sign.ps1 -ExePath target\debug\litecapper.exe
```

脚本生成（或复用）自签名代码签名证书 `CN=litecapper Local Test Signer`，私钥只留在 `Cert:\CurrentUser\My`，公钥导入 `Cert:\CurrentUser\Root` 与 `Cert:\CurrentUser\TrustedPublisher`，用 `signtool`（或 `Set-AuthenticodeSignature`）签名并清除 `Zone.Identifier`。默认当前用户范围，无需管理员；要覆盖同一机器上的其他用户，加 `-MachineScope` 并以管理员运行。

弹窗由来源标记（MOTW）与无受信任签名共同触发，所以两个动作缺一不可。按微软 [SmartScreen 声誉文档](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)，自签名证书在 SmartScreen 声誉上等同于未签名；若仍出现蓝色「Windows 保护了你的电脑」，须在专用测试机上以管理员运行 `-SmartScreenPolicy Off`（写 `HKLM:\SOFTWARE\Policies\Microsoft\Windows\System` 的 `EnableSmartScreen=0`），测试完用 `-SmartScreenPolicy Default` 恢复。

该证书与策略仅限本机自动化测试，禁止用于对外分发、Release 或提交任何 `.pfx` / `.cer` 文件。
