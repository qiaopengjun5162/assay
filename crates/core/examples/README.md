# 内核复用示例

这两个例子回答同一个问题：**「我不想测浙江的数据，怎么把体检内核接到我自己的数据上？」**

内核只依赖 `CatalogSource` 这个平台无关接口；换数据源不需要改 `audit` / `checks` / `proof`
任何一行。示例就是这条边界的可复制证据。

## 示例清单

| # | 文件 | 解决什么 | 运行 |
|---|---|---|---|
| 01 | [`01_own_data.rs`](01_own_data.rs) | 我手上有 JSON，怎么直接跑内核体检 | `cargo run -p assay-core --example 01_own_data` |
| 02 | [`02_custom_source.rs`](02_custom_source.rs) | 数据在数据库或内部 API 里，怎么接进来 | `cargo run -p assay-core --example 02_custom_source` |

都从**仓库根目录**运行。01 还可以传自己的文件：
`cargo run -p assay-core --example 01_own_data -- /path/to/your.json`

## 学习路径

- **只想换份数据看看** → 从 01 开始。它用现成的 `FixtureSource`，你只需要准备一个含
  `platform` / `declaredColumns` / `items` 的 JSON。
- **要接自己的系统** → 接着看 02。它实现了 `CatalogSource` 的全部方法；真正接数据时
  只改 `MySource::new()`，把三张内存表换成你的查询逻辑即可。
- **要看带断言的完整实现** → `crates/core/tests/pipeline.rs`。那个假平台被测试用来
  证明「取数 → 分类 → 聚合」整条链路不依赖浙江平台。

## 与 fixtures 的关系

01 默认读 `fixtures/daily-news.json`——公众号日报条目的形状，不是政府开放数据。
它和 `scripts/reuse-demo.sh` 用的是同一份 fixture：脚本演示 CLI 路径，示例演示库 API 路径。

02 不读外部文件，两条记录直接写在 `new()` 里，目的是让接口形状一眼看全。

两份 fixture 都是测试与示例共用，改格式会同时影响示例和 `tests/`，不会悄悄漂移。

## 产物放在哪

两个示例都写到系统临时目录（打印路径），**不会碰 `web/` 下的冻结快照**。目录里会出现：

- `items.jsonl`：逐条体检结论
- `catalog_snapshot.json`：目录快照，聚合阶段算滞后天数用
- `run.json`：跑批起点，`export` 的 `generatedAt` 从这里读

想接着跑 `checks` / `report`，把这个目录作为 `--out` 传给 CLI 即可。

## 接数据源时的两个硬约束

1. `rows()` 返回的表格**第一行必须是表头**。
2. `detail_raw()` / `preview_raw()` 必须返回**原始响应字节**。证据包对它们算 SHA-256，
   先反序列化再序列化会让哈希对不上原始响应，证明链就断了（项目不变量 2、3）。

示例为此故意在 02 里声明了「摘要」字段但样例不给该列，跑完会看到 `missingFields` 命中——
这正是同一套检查项在识别货不对板，不是示例写错了。
