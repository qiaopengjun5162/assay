# 复用：从参赛作品到能干活的 Agent

> 这份文档回答一个问题：比赛结束之后，assay 能不能不只是留下一份榜单，
> 而是变成一个持续解决自己/公司实际业务问题的工具？答案是能，而且大部分零件已经就位。

## 一句话

assay 的真正资产不是那个榜单，而是「**说的和给的对不对得上、并且每条结论你都能自己验**」这套内核。
它是平台无关的。榜单只是这套内核在「浙江开放数据」这一个数据源上的一次输出。

## 三层结构

```
参赛外壳（一次性）    榜单网站 / 路演稿 / 冻结快照  —— 12-08 之后归档即可
─────────────────────────────────────────────────────────
可复用内核（资产）    体检 · 证据 · 证明 · 检查项 · 门禁  —— 换数据源不用改
─────────────────────────────────────────────────────────
调度与触达（要接）    定时跑批 · 推给人  —— 已有现成零件，见下
```

内核平台无关的**证据**：`CatalogSource` trait（`crates/core/src/api.rs`）只要求实现七个方法，
`audit` / `evidence` / `proof` 全部接收 `&dyn CatalogSource`。
本仓库已有两个实现：内置浙江 `Client`，和 `crates/core/src/fixture_source.rs` 的本地 JSON 适配器。

## 赛前已做的最小演示（可现场复现）

```bash
just reuse-demo
```

它用 `fixtures/daily-news.json`（公众号日报的新闻条目形状）当数据源，
走 `audit → report → checks` 全链路，产物写到临时目录，**不碰 `web/` 冻结快照**。
实测输出：4 条新闻里查出 3 条字段对不上、2 条字段说明不足 10 字、1 条超 90 天没更新。

这证明：**换一份完全不是政府开放数据的数据，同一套内核照样查出问题。**
路演可以据此说一句：这是 AI 基础设施，不是一次性脚本。

### 字段是怎么映射的

一个新闻条目被当成一个「数据集」体检：

| 日报/新闻概念 | 映射到 assay | 触发的检查 |
|---|---|---|
| 模板声明的字段全集 | `declaredColumns` → 声明字段 | 与非空实际字段比差集 → 字段对不上 |
| 条目实际返回的字段 | 非空字段 → 样例表头 | 缺摘要/作者 → `missingFields` |
| 发布时间 `publishedAt` | 目录 `updateTime` | 超期 / 停更检查 |
| 摘要 `summary` 字数 | `descriptionLen` | 说明过短检查 |

于是「日报声称每条都有摘要和作者，某源实际只给了标题和链接」这种货不对板，
用的是和 24,397 个政府数据集**完全相同**的 10 条检查，不是另写一套。

## 赛后接真实业务：公众号日报体检

选定的第一个落地场景：每天 08:00 公众号日报推送**之前**，先验当天抓的数据有没有货不对板，
有问题先拦下来，别把缺字段、超期的内容发出去。

### 已完成：数据源适配器（2026-11-26）

`--source news:<path>` 直接读 qunmind 的 `PublicNewsItem` 数组（snake_case、无 id、
Option 字段），**上游不用改数据结构**：

```bash
assay --out /tmp/x --source news:fixtures/qunmind-items.json audit --threads 2
assay --out /tmp/x report
assay checks --items /tmp/x/items.jsonl --catalog /tmp/x/catalog_snapshot.json

# 或者一键跑完三步并逐条列出缺哪个字段
just reuse-news
```

实现：`crates/core/src/news_source.rs`（`NewsSource`），CLI 分支在 `make_source()`；
上游导出见 qunmind PR [#53](https://github.com/qiaopengjun5162/qunmind/pull/53)
（`qunmind export-items --output items.json`）。

### 口径决策（被真实数据改过一轮，改动前先读）

**第一版是错的。** 当初按「日报模板会展示哪几列」定了 7 个声明列
（title / source / url / summary / author / published_at / category），拿 qunmind 真实
导出的 59 条跑一遍，`schemaMismatch` 是 **59/59**。100% 命中不是发现，是尺子错了。

改成只留 `String` 字段（3 个）后仍然 **35/59**——因为样例表头是按条目内容动态生成的
（3~7 列），固定声明列必然和它对不上，`schema-count` 在比「3 ≠ 7」。

根因是概念错配：assay 的一致性维度问的是「平台**声明**了某列，实际却没给」，
而这个场景**没有独立声明方**——列名就是 assay 按条目内容生成的，
`PublicNewsItem` 的 `Option` 字段表达的是「上游本来就可能没有」，不是承诺。
先虚构一个承诺、再宣布它没兑现，结论必然全中，也就没有信息量。

最终口径：

- **声明列 = 这条实际给出的列**（`meta.columns` 直接取样例表头）。`schema-*` 恒为 0，
  这是**正确结果**，不是漏检。用这个源时别把「六维全绿」读成「内容很好」——
  一致性 / 完整性 / 可访问性三个维度都需要「独立声明方」才成立。
- **这个源真正能查的是内容与时间**：`desc-too-short`（说明太短）、`lagOver90Days`（超期）。
- **id 由 assay 派生**：url 的 sha256 前 16 个 hex；没有 url 时退化到 `title|published_at`。
  不用 `safe_id(url)`——长链接会被截断到 64 字符而撞车，中文标题更会被替换成一串下划线。
- **RFC3339 时间直接可用**：`parse_update_time` 按固定位置读日期与时分秒，
  `2026-11-25T08:00:00+00:00` 能正常算 `lagDays`。有单测钉住这条——若改成「只认空格
  分隔」，超期检查会静默失效，而且不报错。
- **榜单标题不许写死「浙江」**：`audit` 把平台名写进 `run.json`，`aggregate` 读它拼标题。
  浙江场景沿用旧叫法，其他源用「<平台名> · 数据体检榜」，缺平台信息时用中性标题，不猜。
  用新闻条目跑出来的榜首原来印着「浙江开放数据健康榜」——数据是新闻、地名是浙江，
  这种误导没人会当数据去校验，只能靠测试钉住。

### 真实数据实测（2026-11-26，59 条 / 9 个来源）

一条命令跑完（推荐，末尾给人话摘要）：

```bash
# 上游导出（需要 config 里至少启用一个 public_sources）
qunmind export-items --output out-news/items.json

# 体检 + 摘要，产物落在 out-news/
just news-check out-news/items.json

# 也可以一步到位：先调 qunmind 导出再体检
just news-check --export
```

脚本是 `scripts/news-check.sh`，它只做三件事：`audit` → `report` → `checks`，
再用 `summary.json` / `items.jsonl` 拼一段中文摘要（条数、来源分布、说明缺口、
超 90 天、一致性错位、最该补说明的 5 条）。**退出码只看跑没跑通**：
查出一堆问题也算成功——这点和 `scripts/reuse-news.sh` 正好相反，那个是演示，
查不出问题反而算失败。

拆开是这三步（想自己接管产物时用）：

```bash
assay --out /tmp/x --source news:/tmp/qunmind-items.json audit --threads 2
assay --out /tmp/x report
assay checks --items /tmp/x/items.jsonl --catalog /tmp/x/catalog_snapshot.json
```

| 指标 | 数字 | 怎么读 |
|---|---|---|
| 条目数 | 59 | 9 个来源；`wublock123` 返回 401 被跳过，不阻断 |
| 字段不一致 | 0 | 结构自洽，正确结果 |
| 说明不足 10 字 | 49 / 59 | 大部分 RSS 条目只有标题、没摘要，编辑要自己补 |
| 超 90 天未更新 | 1 | 一年前的旧闻混进今天的日报素材 |

判断「今天这份素材能不能发」就看后两行。傍晚用同一条配置复跑得到 61 条，
并且过了发报门禁（`GATE=PASS`）；数字随上游变化是正常的，实测记录见
`docs/SCHEDULING.md` 第七节。

### 还差什么（按顺序）

1. ~~qunmind 导出条目~~ **已完成**（2026-11-26）：`PublicNewsItem` 加 `Serialize`，
   CLI 加 `export-items`，复用日报聚合链。
2. **接调度**：脚本侧**已完成**（2026-11-26）：`scripts/news-check.sh --export --gate`
   一条命令跑完导出 → 体检 → 发报门禁；门禁三档、阈值依据和 cron 操作单见
   `docs/SCHEDULING.md`。**生产 cron 未挂**——本会话无服务器权限，由能登录 Hermes
   的同事按操作单先空跑一周、再接拦截。
3. **接触达**：脚本侧**无需新增**——拦截时把 `docs/SCHEDULING.md` 4.5 那条命令
   从日志里拼出的文本贴到 WeCom（小满/二花已有通道）或 Obsidian 即可。
   通知这一步和 cron 是同一个上线动作：没有通知就先别真的拦发报。

内核（audit / evidence / proof / checks / 门禁）**一行不用改**。

## 换源前先核对外部口径：同一个平台的两个接口会给出不同的 total

换数据源、或者核对「平台到底有多少条」时，先确认**对方页面用的是哪个接口**。
2026-12-07 在浙江平台上实测到一次分歧：

| 端点（同一请求体，只换路径） | `result.total` | 谁在用 |
|---|---|---|
| `POST /dopServer/dataCatalog/dataQueryPage` | 24,395 | 本项目 `crates/core/src/api.rs` |
| `POST /dopServer/dataCatalog/categoryQueryPage` | 24,394 | 平台页面 `#/dataCatalogIndex` 的「共计 N 条」 |

各全量翻 244 页（零失败页），用业务键 `sourceCode` 做多重集差集：只在 `dataQueryPage`
多 1 条，只在 `categoryQueryPage` 多 0 条。多出来的是「浙江省审计厅政务公开工作年度报告信息」
（`sourceCode=330000TAB0220260813000001`，省级 / 无条件开放 / 建于 2026-08-19）——
它进了检索索引，没进分类统计视图。页面上的分组也自洽：省级 4,261 + 地市 20,044 + 企事业 89
= 24,394，无条件开放 20,930 + 受限 3,464 = 24,394，所以不是页面算错，是它少收录了这一条。

换源时会再遇到两个坑：

- **两个接口的 `id` 是两套不相交的标识空间**。按 `id` 做差集会得到「24,395 条全不相交」
  的假象；比对差异只能用 `sourceCode` 这类业务键做多重集差集。
- **同一个字段名在两套视图里语义不同**：`dataQueryPage` 返回的 `sourceType` 全是 `A`，
  `categoryQueryPage` 全是 `E`。别拿它做互相校验，也别据此推断共享类型。

结论：我们抓全量用 `dataQueryPage`，对外就说「接口 24,395、页面 24,394，差的一条是某条
目录没进分类视图」；不要说「平台是 24,395」——观众打开页面会看到 24,394。这是外部行为，
平台随时可能改，上述数字只代表 2026-12-07 那一刻。

## 边界与诚实说明

- **CLI 编排层不是完全零改动**：`--source` 这个选择点是本次新加的；接真实源时要在这里加一个分支。
  内核层确实零改动，但「整个程序零改动」是假的，别对外这么说。
- **准确评价仍不做**：assay 回答「说的和给的对不对」，不回答「新闻内容是不是真的」。
  后者需要权威源，没有权威源去评就是编（见 `docs/DECISIONS.md`）。
- **超期阈值复用政府数据的口径**（90 / 365 天）。新闻是日更内容，这套阈值偏宽松；
  接日报时应在 `checks.rs` 里加新闻专用阈值——但这就是「改尺子」，要走口径对齐流程。
- **演示数据是编的**：`fixtures/daily-news.json` 里的条目是构造的，只为演示检查链路，
  不是真实抓取结果。赛后接真源时替换掉。

## 相关

- `docs/PITCH.md` — 比赛路演口径
- `docs/SCHEDULING.md` — 发报门禁三档、阈值依据、cron 操作单（生产未挂）
- `docs/ARCHITECTURE.md` — 内核分层与不变量
- `docs/DECISIONS.md` — D20（证明针对快照）、D31（曲线只记原始计数）
