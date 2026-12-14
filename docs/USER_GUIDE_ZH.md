# 数验 Assay 使用指南

> 给第一次接触这个项目的人。读完你应该能回答三件事：这站点怎么看、我自己的数据怎么查、结果怎么读。
> 想看设计原理和取舍去看 [ARCHITECTURE.md](ARCHITECTURE.md)；想看换数据源的代码细节去看 [REUSE.md](REUSE.md)。

## 一、先搞清楚：网站是"展板"，工具才是"体检仪"

很多人第一眼会问："我自己的数据放哪进去？"——网站上没有**服务端**输入口，这是**故意的**，不是没做完：数据一旦提交到服务器，就要有人对它负责，也可能被人改。浏览器里可以本地载入一份 `data.json` 换展示（见 3.4，不上传、不跑判定）；判定本身始终在你本机跑。

| | 网站（你打开的网页） | 命令行工具（下载的技能） |
|---|---|---|
| 是什么 | 一次真实跑批的**冻结快照** | 能对你自己的数据跑同一套检查的**体检仪** |
| 数据 | 固定是 2026-12-08 浙江 24,397 个数据集 | 你给什么就查什么 |
| 为什么这样 | 证据要能被任何人 checkout 复核，快照不能随用户改动而变 | 你本地跑，产物只在你自己的目录 |
| 能不能改 | 服务端不能，也不该改；浏览器可本地载入一份 `data.json` 换展示（不跑判定） | 能，`--source` 指到你的文件 |

一句话：**网站是"证明这套方法能查出什么"的样品间；要查你自己的数据，用工具在本地跑。**

## 二、不装任何东西：直接看网站

打开 **https://qiaopengjun5162.github.io/assay/**

不用注册、不用登录、手机上也能开。三步走完：

1. **看最离谱的一条**：首屏那个案例——页面写 7 个字段、实际给 92 列，点"现场验一条"进详情。
2. **看概览图**：四张图把整批数据的更新周期、字段错位、停更部门、滞后分布画出来；点部门条能直接筛过去。
3. **自己验一条**：详情页拉到"证据包"，点 **"在浏览器里重算 SHA-256"**，浏览器当场把两份原始文件取回来重算哈希，逐字符对照页面上印的值。这一步不用装 Rust、不用开终端。

## 二点五、30 秒当场试一眼（本机有 Rust 的话）

想先感受"换数据能查"再决定要不要装工具？在仓库根目录敲一条：

```bash
bash scripts/demo-onstage.sh 你的数据.json
```

它会把那份 JSON 当场体检，直接打出「查了 N 条，字段对不上 X / 超期 Y / 说明不足 Z」的人话清单。
不带路径时它只列演练计划（十步，不起浏览器）；要让它真按规模演练界面，加 `--run`。
格式不对它会先点名缺什么字段，不会静默给个错结果。这一步的产物只在临时目录，退出即删，不碰网站数据。

## 三、查你自己的数据（三步，可复制）

### 3.1 准备一个 JSON 文件

照着这个格式存成 `mydata.json`（字段说明见下表）：

```json
{
  "platform": "我的数据",
  "declaredColumns": ["title", "source", "url", "summary", "author", "publishedAt", "category"],
  "cycle": "按日",
  "items": [
    {
      "id": "a001",
      "title": "一条真实条目",
      "source": "来源名",
      "url": "https://example.com/1",
      "summary": "这里写摘要，太短会被检查抓出来。",
      "author": "作者名",
      "publishedAt": "2026-11-22",
      "category": "分类"
    }
  ]
}
```

最省事的起点：直接拿仓库里的 [`fixtures/daily-news.json`](../fixtures/daily-news.json) 改。

| 字段 | 必填 | 作用 |
|---|---|---|
| `platform` | 是 | 报告标题用，写你的数据源名字 |
| `declaredColumns` | 是 | 你**承诺**每条数据都有的字段。assay 拿它和实际给出的字段比对，缺的就是"货不对板" |
| `cycle` | 否 | 更新周期，如"按日""每周" |
| `items` | 是 | 你的数据条目数组，每条是一个对象 |
| `id` | 否 | 条目标识；没有时 assay 用 url 自动派生 |
| `publishedAt` | 否 | 发布时间，用来算"超期/停更"；支持 `2026-11-22` 和 RFC3339 |

> **一个常见坑**：`declaredColumns` 是你真的承诺会给的字段，别把所有可能字段都塞进去。
> 承诺多了、实际没给， assay 会正确报"字段对不上"——但那说明你的承诺写错了，不是数据有问题。
> 没有独立承诺方时（比如样例列名是按条目内容动态生成的），就直接把实际给出的列当声明列，这时一致性检查恒为 0 是**正确结果**。详见 [REUSE.md](REUSE.md) 的口径决策。

### 3.1.1 手上是 CSV？直接喂给 `check`，不必先转成 JSON

如果你手上就是一张表（导出成 `.csv` 的清单、台账），不用照 3.1 先改成 JSON——`check` 能直接吃 CSV，跑的是同一套检查项，结论口径不变。二进制仍按 3.2 那一步下载，拿到 `assay` 再跑下面的命令。

默认 `--csv-mode table`：把整份表当成**一个数据集**，表头那行就是它的"声明字段"，下面的行是样例。

```bash
# 整份 CSV = 一个数据集（表头当声明，数据行当样例）
./assay --out out-csv check --csv fixtures/csv-table-demo.csv
```

如果你的 CSV 是**一行一个数据集**的目录（每行带编号、名称、更新时间、部门这些列），换成 catalog 模式，把列名一一指认给它：

```bash
# 每行 = 一个数据集：列映射喂时效性、完整性这些检查
./assay --out out-csv check --csv fixtures/csv-catalog-demo.csv --csv-mode catalog \
  --csv-id code --csv-name title --csv-time updated --csv-dept dept --csv-cycle cycle --csv-desc summary
```

`--csv-*` 的映射只在 catalog 模式生效，少给会直接报错——它不猜你的列名。跑完接着 `./assay export --out out-csv --dest out-csv/data.json`，就能像 3.4 那样在浏览器顶栏点「载入我的 data.json」看你这批结果：判定始终在本机，浏览器只换展示，**不上传**。

> CSV 按 UTF-8 读（带 BOM 能容错）；非 UTF-8 或超大文件会明确报错，不会静默给你一个错结论。

### 3.2 下载工具并跑一遍

到 [Releases](https://github.com/qiaopengjun5162/assay/releases/latest) 下载你平台的压缩包（macOS / Linux / Windows 五平台，每个带 `.sha256`），解压出 `assay` 二进制。

```bash
# ① 体检：--source 指向你的 JSON
./assay --out out-mine --source mydata.json audit --threads 2

# ② 聚合成汇总
./assay --out out-mine report

# ③ 逐项列出检查命中
./assay checks --items out-mine/items.jsonl --catalog out-mine/catalog_snapshot.json

# ④ 确权预检卡与合规自查表（只列机器可验的事实与留白项，不评分）
./assay --out out-mine provenance
```

不想下载二进制、本机有 Rust？在仓库根目录跑 `just reuse-demo`，用内置演示数据走完整条链。

**在线数据源（可选）**：接赛事受限开放数据接口时，用一条 `check` 把体检→检查项→确权/合规→封存→复核串起来：

```bash
# 批量：抽 30 条
./assay check --source hzdata: --limit 30

# 单份：只查一个 sourceCode（仍会先拉全量目录，保证滞后天数算得出）
./assay check --source hzdata: --id S330000TAB0220210528000532

# 上百份：把 ID 写进文件，一行一个（空行与 `#` 开头的注释忽略），可与 --id 叠加
./assay check --source hzdata: --id-file ids.txt

# 加独立字段基准：把「声明 vs 实际」变成真对照（接口自己不返回字段清单）
./assay check --source hzdata: --limit 30 --field-baseline <目录字段清单.csv>

# 想连证明一起出、出门就能打包：末尾加 --prove（本机需装 Lean）
./assay check --source hzdata: --limit 30 --field-baseline <目录字段清单.csv> --prove
```

**空 ID 文件不是「没限定」。** 文件里一条 ID 都没有时会直接报错：照它跑等于退回全量体检，
一次本该查 100 条的跑批会变成几十分钟。想要全量就别传 `--id-file`。

**同一个产物目录不会被静默重跑。** 目录里已有结果（`done.txt`）时，不加 `--resume`
会直接报错：续跑加 `--resume`，想从头重跑就换一个 `--out`。默认替人决定「续跑」
的后果是：体检一条没跑（`audited=0`），后面的聚合、封存、证明却拿着上一轮的
`items.jsonl` 报出一批「新结论」——这种假绿比失败难查得多。

**时间戳覆盖率太低会在开跑前被拦下。** 在线平台降级时会返回「页数、条数都对、只有 `updateTime`
大面积空掉」的目录：滞后中位数与「超 90 天」于是算在剩下那一小撮上，看着像变好
（2026-11-18 那批 82% 没有时间戳，中位滞后 115 → 165 天）。`audit` 拉完目录就判覆盖率，
低于 90%（目录 20 条以上）直接拒跑，并报出「多少条里有多少条」：

```bash
# 平台恢复后重抓（推荐，换一个 --out 别覆盖旧批）
./assay --out out-retry audit
# 来源本身就不带时间戳时，显式放行
./assay --out out-x audit --allow-thin-catalog
```

本地文件源（`news` / `fixture` / `csv`）**同样拒跑**——薄样本上的滞后指标照样不可信——
但成因与出路说另一套：它们没有目录接口可降级，缺的是条目自己的时间字段
（news 的 `published_at`、fixture 的 `publishedAt`、CSV 的 `--csv-time` 列），补上再跑。

拒的时候目录快照已经落盘（`catalog_snapshot.json`），能复查那一份目录长什么样，
但一条详情都不抓——不白花二十分钟。页面上也会把分母印在滞后两格旁边
（「样本 24,261 条（99.4%）」），覆盖率低于判定线时压成琥珀。

**续跑只续同一批。** 跳过看的是 ID（不是「第几条」），所以目录顺序变了也不会重复体检；
但 `--limit` / `--id-file` 和上一轮不一致时会直接报错——那不是续跑，是把两批拼起来。
想扩大批次就换一个 `--out` 重跑。

**换一个平台：`--source hzdata:`（赛事受限数据接口）。** 目录与详情都可匿名枚举：

```bash
# 目录 23,897 条 / 239 页；详情一次给 metadata + preview 样例
./assay --out out-hz --source hzdata: audit --limit 5
```

这个接口不给字段清单，声明只能取自样例表头，所以 schema 三项对它是重言式——
报告里写明「样例级」，不把它当成「字段全对」的发现（口径见 `docs/ARCHITECTURE.md` 第 8 节）。

### 3.2.1 两次跑出来的东西一样吗：`diff`

改了一行代码、换了一个线程数、或者只是重跑一次，怎么确认「结论没被顺手改掉」？

```bash
./assay diff out-before out-after
```

它按 `id` 对上两份 `items.jsonl`，逐字段比：

- 哪些 ID 只在一份里（换了批次、换了源、或者某条在上一轮失败了）；
- 哪个字段变了几条，并给一个例子（`0.03 → 0.07` 这种）；
- 共同条目里逐字段一致的占比。

退出码：`0` 逐字段一致 / `1` 有差异 / `2` 比不了（缺 `items.jsonl`、空产物、ID 重复）。

**它只说「变没变」，不说「谁对」。** 一致率 100% 只说明两次跑出来的东西一样，
不说明数据是对的——要判对错，看 `checks` 和证据复核。

### 3.3 看懂结果

`report` 会在屏幕上打印几个数，重点看这几个：

| 输出 | 人话 |
|---|---|
| `schemaMismatch` | 声明字段和实际字段对不上的条数 |
| `lagOver90Days` | 超过 90 天没更新的条数 |
| `emptyRateOver30` | 样例里空值率超过 30% 的条数 |
| `withPreview` / `audited` | 拿到样例的条数 / 总条数 |

`checks` 会逐条列出检查项和命中数，分母是**全量条数**，不是网页快照的前 500 条。

如果想把你的数据也变成网页那样的数据集目录和证据包（进阶），再加这三步：

> **`prove` 的 Lean 版本**：这一步要调本机 Lean 4。**v0.2.10 及更早**的发布包不带版本锁，
> 直接在下载目录跑时 elan 会去装自己的默认版本，实测只打印一行
> `waiting for previous installation request to finish` 就卡住好几分钟。两个办法：
> ① 把仓库根目录的 `lean-toolchain`（`leanprover/lean4:v4.27.0`）复制到当前目录；
> ② 加环境变量 `ELAN_TOOLCHAIN=leanprover/lean4:v4.27.0`。**更新版本的 `assay` 已把这个
> 版本编进二进制，在任意目录跑都会自动对齐，不用再手工设置**；想换版本时显式设置
> `ELAN_TOOLCHAIN` 即可，CLI 不会覆盖你自己的选择。装不了 Lean 就跳过 `prove`、直接跑
> 第三步 `export`，目录和证据包照样出，只是没有证明产物。

```bash
./assay --out out-mine evidence
./assay --out out-mine prove
./assay export --out out-mine --dest out-mine/data.json
```

> `export` 的两个参数别弄混：`--out` 是**产物目录**（刚才 audit 的 `out-mine`），`--dest` 是**导出的 `data.json` 写到哪**。
> 早期教程里的 `--items / --catalog / --evidence` 加位置参数是旧版写法，现在的 `assay export` 已经不认了——照旧抄会报 `unexpected argument '--items'`。

### 3.4 在网页上看自己的数据（不用装网站）

跑完 `export` 你有了一份 `out-mine/data.json`。想看它长成网页数据集目录什么样，**不用自己搭网站**：

1. 打开本站 <https://qiaopengjun5162.github.io/assay/>；
2. 点右上角 **「载入我的 data.json」**，选中你刚导出的 `out-mine/data.json`；
3. 页面立刻换成你的数据：目录、四张图、部门、判定规则都重算成你那批；顶栏会标出「你载入的 xxx.json」，旁边出现 **「恢复展板」** 按钮，点它回到本站的演示数据。

两个字说清边界：**目录是你的，证据不是**。因为你只是在浏览器里换了数据文件，页面上的「证据包」和「在浏览器里重算 SHA-256」读的还是本站展板的原始文件，不对应你这批数据——载入后页面顶部会有一条黄底提示写着这件事。要验自己的证据链，在你本机跑 `assay verify-evidence out-mine/data.json out-mine/evidence`。

> 全程只在你的浏览器里读文件，**不上传**——你的数据不会发到本站或任何服务器。刷新页面就回到展板。
>
> 想在完全离线的环境看（比如内网），自己在`scripts/reuse-demo.sh` 那套流程里用 `assay serve --dir <前端目录>` 起个静态服务即可；那需要一份前端页面（`crates/web/dist`），属于进阶用法。

## 四、历史/趋势：它是怎么攒出来的

网站首屏那块"指标在变好还是变坏"，现在只有一条真实跑批记录——**项目刚开始按周跑，这周才第一条**。它不会补假数据凑曲线（补了就等于画一条假趋势骗人）。

机制已经接好：每周的定时巡检在 `just audit` 之后会再跑一次 `just history`，把这一轮的七个原始计数追加到 `history/summary.json`（同一天重跑是替换、不重复画点），攒到不同日期的第二条时网站会自动长出趋势线。

想手动记一轮要注意两点：光跑 `just audit` **不会**写历史，得再显式跑 `just history`；而且基准日写在**这一批**的 `run.json` 里（抓取那一刻的 `capturedAt`），拿**同一批数据**重跑不会让计数变化，画出来只是一条平线——真趋势只能靠数据本身随周变化累积，不能靠反复跑同一批数据凑点。挂定时任务见 [SCHEDULING.md](SCHEDULING.md)。

曲线只画**原始计数**（滞后数、错位数、整列全空数等），不画"问题分"：分数会随权重变，两把尺子画一张图上就没法比了。

## 五、常见疑问

**Q：准确性为什么不评价？**
没有权威源可比对，评了就是编。项目只查"说的和给的对不对得上、有没有按时更新、能不能取到样例"，这六维里准确性明确写着"不评价"。

**Q：样例级是什么意思？**
完整性来自表头 + 5 行样例，不是把平台全量几亿行都拉下来查。文案里不会说成"全量校验"。

**Q：网站上的 500 条和首页写的 24,397 个是什么关系？**
24,397 是全量体检数；网站目录只展示问题最突出的前 500 条（每条都带证据包和报告）。部门卡里的数字是全量口径，目录条数会单独标注，两个数不混。

**Q：我查出了很多"字段对不上"，是我的数据烂吗？**
先检查 `declaredColumns` 是不是真的承诺了这些字段。很多数据源没有独立声明方，这种情况把实际列当声明列即可（见第三节的坑）。

**Q：我觉得它判错了，能申诉吗？**
能。带四样东西来：数据集 ID、你认为判错的那一条、平台自己给的原始响应或截图、
以及（可选）你的复算命令与输出。时限与改法写在 [申诉通道](APPEALS_ZH.md)：
收件 2 个工作日、初步判定 7 个工作日、30 日内落地。
**纠正的方式只有新增一轮跑批或加一条「已申诉」标注，历史产物原样保留、哈希不变。**

## 五点五、退出码：脚本怎么知道"该不该停"

`assay --help` 末尾就是这张表，这里说同一件事——**1 不是程序崩了**，它是"检查跑了、结论是不通过"：

| 退出码 | 含义 | 什么时候会出现 | 你该做什么 |
|---|---|---|---|
| `0` | 通过 | 门禁全绿；`drift` 判 Healthy；没有基线时首跑只落基线、不判漂移 | 继续 |
| `1` | 结论为不通过 | 门禁红；`drift` 判 Drifted；`verify-evidence` / `verify-reports` / `check-proofs` 发现不一致；Lean 内核拒绝 | 去看**数据/产物**，不是去看命令行 |
| `2` | 跑批不可信 | 输入文件缺失或格式坏；`drift` 判 Suspect | 去看**输入**；这一档不给结论，也**不写基线** |

`2` 单独一档是为了防一件事：跑批本身坏了（样例覆盖率骤降、目录条目骤减），却把这一轮的怪数字当成"漂移"写进基线——脏数据一进对照系，之后所有漂移判断全废，而且不会有人发现。

## 五点六、两条不常用、但别丢的命令

这两条不在主流程里，可一旦要回答「这一条凭什么是这个结论」和「这批产物有没有被改过」，就得靠它们：

```bash
./assay report-one S330000TAB0220210528000532 --out out-mine --to out-mine/report-one.md
./assay bundle-manifest --root web --dest web/manifest.json
```

- `report-one` 是**单条**：给一个数据集 ID，出一份 Markdown（字段差异、原始样例、证据哈希），可以直接贴进评审意见。批量的 `reports` 是一次出前 N 名 N 份，两者不互相替代——想指名看某一条，用它。
- `bundle-manifest` 给目录拍一张「文件名 + SHA-256」的快照，默认写到 `<root>/manifest.json`。配套的 `verify-bundle` 拿这份清单判「缺了 / 多了 / 被改了」，三个方向都会红。清单**不把自己收进去**，所以产物没变时重跑逐字节相同，能直接提交、diff 里只出现真正变过的条目。

## 五点六b、要改阈值之前：先看会翻多少条

阈值写在一处（`checks.rs`），改动会动到全部结论。所以要改就先导出政策、改副本、重放：

```bash
./assay policy-dump --out /tmp/p.json          # 导出当前政策（阈值 + 权重 + 规则 + 指纹）
# 改 /tmp/p.json 里的 descMin，然后重签，否则指纹对不上会拒跑
./assay policy-dump --from /tmp/p.json --out /tmp/p2.json
./assay policy-replay --data web/data.json --policy /tmp/p2.json --sample 3
```

重放只报影响面：逐条规则给出「过→不过 / 不过→过」的条数和三条样例，不重选批次、不重新
生成报告与证明。同一份政策重放翻面必为 0，可以作为「重放本身没算错」的对照。
站点上发布的 `web/policy.json` 由 `check-policy` 门禁盯着，改了阈值忘了重导会红。

## 五点七、把手上的结论交给别人复算：`kit`

你要把「这条数据的空值率是 37.4%」发给别人，而对方不装 Rust、也不打算读你的代码。
光发一个结论没有意义，发整包又太重。`kit` 出的是最小那套：

```bash
./assay kit --out out-mine --dest dist/kit-mine
# 复算包 → dist/kit-mine
#   30 条数据 / 64 个文件；原始字节 563.9 KB；不含可执行文件
#   验：cd dist/kit-mine && shasum -a 256 -c MANIFEST.sha256
#   算：按 RECOMPUTE.md 第二步复算封条（只用 cat / printf / shasum）
```

包里只有四样：`raw/<id>/{detail,preview}.json`（平台接口的原始字节，一个字节没动）、
`seals.txt`（每条数据的合成封条）、`MANIFEST.json` + `MANIFEST.sha256`（标准 shasum 清单）、
`RECOMPUTE.md`（对方照着做的说明）。**没有二进制、没有我们的代码。**

对方的两步，都不需要装东西：

```bash
cd dist/kit-mine
shasum -a 256 -c MANIFEST.sha256          # 每一步都要 OK：字节没被改
# 再按 RECOMPUTE.md 第二步，用 cat / printf / shasum 把每条封条自己算一遍
```

出处不对齐时它会**拒绝出包**，不会安静地打一个「看起来完整」的包：索引里记的字节数或封条
与磁盘上的原始字节不一致、指定的 ID 不在索引里、证据索引是空的——三种都直接报错。
`--id` 可以重复，`--id-file` 一行一个；都不给就是索引里的全部条目。

## 五点八、让它自己补全命令

子命令有二十来个，记不全很正常。补全脚本由命令自身的定义生成，所以不会出现
「帮助里有、补全里没有」：

```bash
# bash：写进 ~/.bashrc 或单独 source 一下
./assay completions --shell bash > ~/.assay-completion.bash
source ~/.assay-completion.bash

# zsh：放进 $fpath（路径按你的安装位置改）
./assay completions --shell zsh > "${fpath[1]}/_assay"

# fish
./assay completions --shell fish > ~/.config/fish/completions/assay.fish
```

支持的 shell 就是这三个；写别的名字会报错（退出码 2），不会安静地给你一份空脚本。

## 五点九、你要是改这个站：分层与门禁

这一节给要动 `crates/web` 的人，普通用户不必读。

页面是 Leptos + WASM 静态站，没有后端。源码按「谁能碰浏览器」分层，由两道门禁机器核对，
不靠记：

- `platform/` 是**唯一**允许 `web_sys` 与裸 `window()` / `document` 的地方，每一处都带
  native 降级——业务层因此能在 `cargo test` 里整页渲染。`check-web-platform` 零容忍，
  命中时直接告诉你该搬去哪个 platform 模块。
- `views/` 只做页面组装，`ui/` 是无状态展示件（不许反向依赖 `views`），`state/` 管地址、
  偏好与信号，`charts` / `format` / `select` 是纯函数，`app.rs` 只留组合根。
- 路由只有 `state/router.rs` 一张表：加了视图不给地址，编译就过不去。页面骨架在
  `ui/navigation.rs`，断点只有一个数（`platform/media.rs`），过渡不支持时怎么降级写在
  `platform/view_transition.rs`。
- 令牌的取值仍只在 CSS；Rust 侧只持逻辑要用的数字与关系，用三处测试回查样式表（D107）。

跑门禁先 `just web`（末尾七项读 `crates/web/dist`，没构建过会退 2），再 `just check`。
54 项里没有「以后补」的那种：新增一道门要同时进 `Justfile` 的 `gates`、
`scripts/gate-negative.sh` 的 `GATES`、`crates/gates/src/gatetiming.rs` 的 `BUDGETS`（原先在
`scripts/gate-timing.py`，见 D154）；要浏览器
还得在 `scripts/check-local.sh` 写清跳过理由并挂进 CI——少一处就是一道不存在的门。

## 相关

- [README.md](../README.md) — 一句话介绍 + 30 秒看懂
- [REUSE.md](REUSE.md) — 换数据源的代码细节与口径决策
- [SCHEDULING.md](SCHEDULING.md) — 公众号日报体检的定时任务操作单
- [docs/OPS_HANDOFF_ZH.md](OPS_HANDOFF_ZH.md) — 给运维同事的交接单
- [crates/core/examples/README.md](../crates/core/examples/README.md) — 库 API 示例：换数据源的最小可复制代码
