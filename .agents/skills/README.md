# AI skill

本目录放可复用的 AI skill，一个目录一个 skill。

**模板只预置「流程型」skill**：正文只编排已有脚本与文档，不复制规则、不解释道理。

| skill | 管什么 |
|---|---|
| `project-onboarding/` | 新项目由模板生成后，按开工清单把骨架填到可开发，判据是 `check-ready.sh` 全绿 |

**内容型 skill（某种语言 / 框架的最佳实践）不预置**：它们依赖项目信息，写出来就是写着 TODO 的存根，而且会与 `.agents/` 的文档形成第二份真相。需要时自建。

## 契约

```text
.agents/skills/<name>/
└── SKILL.md          # frontmatter 必填 name、description
```

- `name`：kebab-case，与目录名一致。
- `description`：一句话说清「什么时候该用」，AI 靠它决定是否加载。
- 正文写步骤与判据，不写「请注意」「值得一提的是」这类填充语。
- 正文不超过 80 行：超了就是在写第二份文档，规则该留在 `.agents/` 里。
- 正文引用的路径（`.agents/…`、`./scripts/…`）必须真实存在；这两条 `scripts/check-fast.sh` 都会判。

## 加载

在 `AGENTS.md` §1 路由表加一行「任务类型 → `.agents/skills/<name>/SKILL.md`」。
`scripts/check-fast.sh` 校验 frontmatter 两个字段、正文行数与引用路径，任一不合即失败；路由表漏登记同样失败（skill 不在豁免范围内）。

## 换 AI 工具

skill 内容与工具无关，只放一份。按所用工具的目录映射，不要复制第二份：

| 工具 | 映射位置 |
|---|---|
| Claude Code | `.claude/skills/<name>/SKILL.md` |
| Cursor | `.cursor/rules/<name>.mdc` |
| 其他 | 按其文档约定映射 |

映射用软链（Windows 需开发者模式）或同步脚本，不要手工复制：复制出来的第二份必然与源漂移。
