# 013 · 本地文件源的「缺 updateTime」警告被归因成「目录接口降级」

## 现象

2026-12-11 拿星科早报的 6 条条目跑新闻线体检：

```bash
bash scripts/news-check.sh out-news-2026-12-11/items.json -o out-news-2026-12-11
```

`assay` 退出码 0，终端打出：

```text
⚠ 警告：6 条里只有 3 条带 updateTime（50.0%），滞后中位数与「超 90 天」是在被削薄的样本上算的；目录接口多半正在降级。
  若同时看到样例覆盖率也塌，按跑批不可信处理，别写基线。
```

这批数据的源是 `news:` 适配器读磁盘上的 JSON，**没有目录接口可降级**——缺的 3 条是 GitHub 项目条目本身没带 `published_at`。

## 影响面

只影响跑批时的终端那一行：`summary.json` / `leaderboard.md` / 报告里都没有这句话，未出仓库，没有坏产物。

真正的代价是**排查方向被指错**：读者会去查一个不存在的接口，而该补的字段（`published_at`）没人提。同一句警告在 `fixture` 与 `csv` 两个本地源上同样会出现。

收口时读代码发现同一类误归因在**更早一层**还有一处：`audit` 的开跑前守卫（覆盖率低于 90%、目录 20 条以上就拒跑）文案同样写死「目录降级 / 平台恢复后重抓」。那一处比终端警告重——它**不让批次落盘**，而 `csv` 的 catalog 模式不传 `--csv-time` 时 `update_time` 全空，25 条就会被它拒掉，出路却指向一个不存在的平台。

## 根因

`crates/core/src/aggregate.rs` 里那条警告（阈值 90%，出处见 [007](007-catalog-degradation-thins-lag-sample.md)）把「缺 `updateTime`」一律归因为「目录接口多半正在降级」。007 的现场是在线平台降级（页数条数都对、只有字段空掉），归因成立；但它对**本地文件源**不成立——`news` / `fixture` / `csv` 三个适配器根本不请求任何接口。

判定链里当时没有「这批是哪种源」这个事实：`run.json` 只记 `platform`（人写的平台名）与 `api`（接口路径文案），两者都是文案，靠字符串匹配去猜会在改文案那天静默失效。

开跑前守卫与混源守卫同样只认 `platform`：前者把成因写死成降级，后者把「同一个源」等同于「同一个平台名」，而 `fixture` / `csv` 的平台名是运行时给的。

## 修复

- 源契约加 `SourceKind`（`remote-api` / `local-file`）与 `CatalogSource::source_kind()`，默认 `RemoteApi`；`news` / `fixture` / `csv` 三个本地适配器显式覆盖成 `LocalFile`。
- `audit` 把 `sourceKind` 写进 `run.json`。
- `aggregate::update_time_warning` 按源类型分三档：本地源说「没有目录接口可降级，缺的是条目自己的时间字段」；在线源**逐字保持原措辞**；老批次没记这个字段时两种可能都写出来，不替它猜。

为什么在源契约这一层修，而不是在 `aggregate` 里按 `platform` 文案分支：文案会改，判据静默失效；让适配器自己声明，判据由单测与契约测试钉住。

同一份 `sourceKind` 顺带收掉另外两处（D137 / D138）：

- 开跑前守卫的**判据不变**（覆盖率低于 90% 一律拒跑，本地源也一样），只把成因与出路按源类型分档：本地源说「缺的是条目自己的时间字段」，在线源逐字不变；措辞收进 `audit::thin_catalog_message`，按 `SourceKind` 穷举。
- 混源守卫 `check_source_matches_run` 从只比 `platform` 改成比 `platform` + `sourceKind`（签名改成收 `&dyn CatalogSource`）；老批次没记 `sourceKind` 时仍只比平台名。

## 防复发

- `aggregate::tests::update_time_warning_attributes_the_gap_by_source_kind`：三档措辞各钉一条，且互不串（本地源不许出现「目录接口多半正在降级」）。
- `aggregate::tests::remote_warning_is_unchanged_from_the_shipped_wording`：在线源那句逐字钉住，改一个字就红。
- `aggregate::tests::source_kind_is_read_from_the_recorded_key`：只认 `sourceKind`，键名写错必须退回「没记」。
- `audit::tests::run_json_records_whether_the_source_is_a_local_file`：`run.json` 必须如实记下两种取值。
- `crates/core/tests/source_contract.rs` 第 11 条：逐源核对声明是否如实（期望值写在 case 里，不由源自己反推）。
- `assay-judge`：`source_kind_as_str_is_an_artifact_contract` 与 `default_source_kind_is_remote_api` 钉住产物字符串与默认值。
- `audit::tests::a_thin_local_catalog_is_refused_with_the_local_cause`：本地源仍拒跑，但消息里不许出现「目录降级」与「平台恢复」。
- `audit::tests::a_thin_online_catalog_still_says_degradation`：在线源那句逐字不变。
- `audit::tests::mixing_a_local_source_into_an_online_batch_is_refused` / `the_same_kind_is_allowed` / `an_old_batch_without_source_kind_is_still_allowed` / `another_platform_is_still_refused`：混源守卫的两层比对各钉一条。

四处注入都验过有牙（改完即还原，`git diff` 无残留）：`match` 恒取 `None`、键名写成 `source_kind`、`audit` 写死 `remote-api`、`news` 改报 `RemoteApi`——四种都当场红。

## 证据

- 实跑输出：上面那段警告原文（2026-12-11，产物在 `out-news-2026-12-11/`，该目录不入库）。
- 修复后重跑同一份导出（重编 release 二进制后 `bash scripts/news-check.sh out-news-2026-12-11/items.json -o <临时目录>`，临时目录用完即删）：`run.json` 记下 `sourceKind: "local-file"`，终端改成「……这一批是本地文件源（fixture / news / csv），没有目录接口可降级——缺的是条目自己的时间字段（news 的 published_at、CSV 的更新列），补上再跑。」
- 注入实验：四次全部红，报错分别指向本地源措辞、键名、`run.json` 取值与 news 源的声明。
- 变异门禁：本轮 `just mutants` 报的两条未登记存活（`export.rs` 的 `captured_at_of` / `keep_only_this_batch`）都是**超时**，与本次改动无关；定向复跑 `-F 'captured_at_of|keep_only_this_batch'` 实测 29 个变异体 28 杀死 / 1 不可编译 / 0 存活。本次新增的 `source.rs` 变异体（`SourceKind::as_str` 的两处字符串）都被新单测杀死。
- 开跑前守卫的端到端（重编 release 后，本地 CSV catalog 25 条、不传 `--csv-time`，临时目录用完即删）：退出码 2，报「本地文件源缺时间字段：25 条里只有 0 条带 updateTime（0.0%，低于 90%）……这一批没有目录接口可降级——缺的是条目自己的时间字段（news 的 published_at、fixture 的 publishedAt、CSV 的 --csv-time 列）」；加 `--allow-thin-catalog` 后照跑，25 条体检完成、失败 0。
- 定向复跑 `cargo nextest run -p assay-judge -p assay-core --all-features`：576 条通过、2 条跳过。
- PR：本条随修复一并提交，PR 号见该 PR 正文。
