# 深圳适配器双实现：对比与选型报告

> 状态：**分析建议，不是结论**。两条分支都还活着、都未合并进 `refactor/raw-table`，
> 本文只做事实对比，不替任何一方合并、不改任何一方的文件。最终取舍由维护者定。
>
> 生成于 2026-12-05。对照对象：`feat/shenzhen-catalog` @ `5dc1865`（下文 A）
> 与 `feat/rule-parity` @ `cb8de0b`（下文 B），共同基点 `1629a84`。

## 一、为什么会有这份报告

多 AI 并行开发时，两个 worker 各自领了深圳目录适配器：A 的提交
`1859c48`（T001/T002）、B 的提交 `a1f24a3`，都在同一天写了
`crates/core/src/shenzhen_source.rs`，却**互不知情**。等发现时已经分叉：

| | A（feat/shenzhen-catalog） | B（feat/rule-parity） |
|---|---|---|
| 独有提交 | 4 | 3 |
| `shenzhen_source.rs` | 683 行 | 870 行 |
| 该文件单测 | 14 个 | 16 个 |
| 已推送远端 | 是（`origin/feat/shenzhen-catalog`） | 否 |

两版不是"同一份代码改了几行"，而是在**核心命题上给了相反答案**（见第三节）。
合并时不会有干净的 auto-merge，必须**先定方向再动手**。这份报告把判断依据摆齐。

## 二、两版各自做了什么

### A 版（683 行，已推送）

- 目录：`POST /data/api/findPageByParams`，`pageNo` 从 1 起，并行补页
  （`util::parallel_fill`），缺任何一页整批作废。
- 样例：`GET /api/{resId}/1/service.xhtml`，`appKey` 环境变量 `SZ_APPKEY`；
  `new()` 自己从环境读，`with_key(Option<String>)` 可注入。
- **接进了 `tests/source_contract.rs`**（`sz_case()`，第 37/69/177 行），
  契约测试从 4 源扩到 5 源。
- 实现了 `detail_request` / `preview_request`（证据出处不带 key，D79）
  与 `declared_origin()`（`SampleHeader`，如实标注 schema 对照是重言式）。
- 之后又做了 T003 的三态逾期判定（`5dc1865`），正在改 `docs/DECISIONS.md`
  ——**这个文件此刻有未提交改动，属于另一个 worker**。

### B 版（870 行，未推送）

- 目录：`pageSize=2000` 两页取全，顺序走页；采用"短页即末页"，不依赖平台
  自报总数（`apiList` 里 `count` 恒为 0）。`PAGE_SIZE` 常量集中。
- 样例：`appKey` 环境变量 `SZ_APP_KEY`（**下划线，与 A 不同**），CLI 从环境
  读入后 `with_key(key)` 链式注入；`with_base()` 可注入基址。
- 单测里内嵌 stub HTTP 服务器（`Stub` / `catalog_body` / `stub()`），把
  "请求带 pageNo+size""满页跟下一页""服务端错误重试""形状错误不重试"
  钉死——这是 A 版没有的测试维度。
- **没有接进 `source_contract.rs`**：该文件里 grep 不到 `sz` / `SzSource` /
  深圳，仍是 4 个源。

## 三、决定性差异：核心命题相反

这是选型的关键，不是风格差异。

**A 的立场**：有 `appKey` 就能逐条体检。`meta()` 在有 key 时抓样例，表头取自
样例首行，`declared_origin()` 诚实地写 `SampleHeader`（schema 对照是重言式）。
无 key 才报 `Unusable`。

**B 的立场**：即使有 key 也**不**逐条体检。`meta()` 无条件 `Unusable`，理由是
目录只给 `openFieldCount`（字段**数量**），不给字段名和说明文字；把
`description_len` 记 0 会让 2,781 条全部命中 `desc-too-short`——那不是发现，
是尺子没对齐。要开闸得先定"拼音缩写 ↔ 中文"口径（任务图 T003）。

两版都在模块文档里写了"有 key 才能开"，但对"有 key 之后开不开"给出相反
行为。B 的谨慎有道理（口径确实未定），但 A 用 `declared_origin` 如实标注也
不是假装一致。**真正的问题不是谁对，而是这个决定不该由两个 worker 各自
偷偷做**——它正对应任务图 T003，理应走决策条目，而不是藏在适配器实现里。

## 四、门禁事实（可复核）

项目 `api.rs` 第 127 行写明：

> `detail_request` / `preview_request` 默认 `None` 只为兼容测试桩；
> **生产适配器必须实现**，`tests/source_contract.rs` 会逐源检查（缺一个就红）。

实测对照：

| 检查项 | A | B |
|---|---|---|
| 深圳进入 `source_contract.rs` 名单 | 是（5 源） | **否（4 源）** |
| `detail_request` / `preview_request` 实现 | 是 | 否（走 trait 默认 `None`） |
| 契约覆盖：证据出处绝对地址、不带 key | 是 | 深圳**未验** |
| 契约覆盖：`rows_from_raw` 与 `rows` 同源（D20） | 是 | 深圳**未验** |
| stub 服务器测试（重试/形状错误不重试/分页请求参数） | 否 | **是**（更扎实） |
| live 测试是否 `#[ignore]` | 是 | 是 |

**结论**：B 的深圳实现绕过了项目为适配器设的整条契约门禁。它自己的 stub
测试覆盖了 HTTP 往返，但契约门禁查的是另一组东西（证据出处、字节同源、
坏字节报错、声明来源标注）——这些在 B 上**没有任何测试在看**。这是选型的
硬约束：任何要合并的版本，都必须先接进 `source_contract.rs`。

## 五、建议（不替代维护者决策）

1. **以 A 为主线合并**，理由是可证伪的门禁覆盖：它接进了契约测试，
   证据出处不带 key、解析同源这些项目铁律有人守着。B 绕过的那部分不是
   可选项。
2. **把 B 的 stub 测试迁移进 A**，而不是丢掉：B 的
   `catalog_request_carries_page_no_and_size` / `full_page_is_followed_by_the_next_page_no`
   / `server_errors_are_retried_before_giving_up` / `shape_error_is_not_retried`
   四个测试补的是 A 的真实盲区（A 只用内联样本，没有 HTTP 层测试）。
   `with_base()` 注入基址也是 B 的干净设计，可一并搬。
3. **`meta()` 行为等 T003 决策落地再定**：不要由任一方 worker 继续在适配器
   里各写各的。T003 的目标文件 `docs/DECISIONS.md` 此刻正被另一个 worker
   修改——本报告刻意不碰它。
4. **统一环境变量名**：`SZ_APPKEY`（A）与 `SZ_APP_KEY`（B）必须选一个，
   并在 `docs/audit/SHENZHEN.md` 和 CLI 帮助里同步。建议 `SZ_APP_KEY`
   （下划线，`SZ_KEY_ENV` 常量在 CLI 侧已有使用），但这属于口径决定，
   不是技术必然。
   **2026-12-06 已定：用 `SZ_APPKEY`**（合并进来的实现是 A 的写法，
   `shenzhen_source::KEY_ENV` 是唯一来源）。其余文档已按这个名字统一，
   此前 `ARCHITECTURE` / `HANDOFF` / `USER_GUIDE` / `PROGRESS` 四处写的是
   `SZ_APP_KEY`——按文档设环境变量的人会得到「缺 appKey」，而代码永远不会读他
   设的那一项。
5. **合并前两版都别再单独加功能**：继续各写只会扩大分叉面。

## 六、本文档不做什么

- 不改 A、B 任何一方的分支与文件；不碰 `docs/DECISIONS.md`（有主）。
- 不合并、不推送、不关分支。
- 不把"建议"写成"已决定"——两版都还没进主工作区，维护者未拍板。

## 附：复核命令

```bash
# 两版差异与规模
git -C vendor/wt-shenzhen show HEAD:crates/core/src/shenzhen_source.rs | wc -l
git -C vendor/wt-rule-parity show HEAD:crates/core/src/shenzhen_source.rs | wc -l
git merge-base feat/shenzhen-catalog feat/rule-parity

# 契约名单：A 有深圳，B 没有
git -C vendor/wt-shenzhen show HEAD:crates/core/tests/source_contract.rs | grep -i shenzhen
git -C vendor/wt-rule-parity show HEAD:crates/core/tests/source_contract.rs | grep -i shenzhen  # 空

# trait 契约原文
grep -n -A 8 'fn detail_request' crates/core/src/api.rs
```
