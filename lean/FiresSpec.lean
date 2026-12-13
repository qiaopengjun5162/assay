/-!
# `fires_core` 的 Lean 规格

这份文件回答一个 Rust 单测回答不了的问题：**规则本身对不对**。

现有证明（`TopProofs.lean`）证的是「这批数据满足/不满足阈值」——数据是前提，
规则是给定的。如果 `fires_core` 自己把 `>=` 写成 `>`，定理照样全过，
因为定理和实现用的是同一份代码。规格是「规则应该是什么」的独立描述，
与 `crates/core/src/checks.rs` 的实现逐组合对账（`just check-rule-parity`，本体在
`crates/gates/src/ruleparity.rs`）：

- 规格（本文件）：只写 Bool 语义，不引用任何 Rust 代码，改动理由只能是「规则该这样」；
- 实现（Rust）：从 `Dataset` 取事实的薄壳 + `fires_core`；
- 对账：枚举纯事实域的全部组合，两侧逐条比，不一致就是有 bug——不猜哪边对。

## 这里的 `DESC_MIN = 10` 是第二份字面量，为什么要这样

AGENTS.md 不变量 10 要求阈值只在 `checks.rs` 出现一次。规格是刻意的例外：
规格如果引用实现里的常量，就变成「实现和自己相等」，什么都没验证。
两份数字由 `check-rule-parity` 守着逐组合相等——这是一条新的、可执行的对账，
不是又一处需要人记的副本。

## 域是怎么选的

十个判定各自只依赖一个派生条件：

| 判定 | 依赖的派生条件 |
|---|---|
| schema-count / field-set / naming-only | `schema_kind` 等于某一类（5 类取值） |
| all-empty-column | `all_empty_cols > 0` |
| empty-rate-high | `empty_rate_high`（薄壳用 `> 0.3` 算出） |
| stopped-update | `stopped` |
| overdue-claim | `overdue` |
| desc-too-short | `desc_len < 10`（边界 9 / 10 两个见证） |
| no-preview | `!has_preview` |
| preview-header-only | `has_preview && sample_rows == 0`（边界 0 / 1） |

所以「全部组合」指这些派生条件的所有取值组合：5 类 schema × 2（全空列）×
2（空值率高）× 2（说明长度边界）× 2（有无样例）× 2（样例行边界）×
2（停更）× 2（逾期）= 640 组输入，× 10 条规则 = 6,400 条结论。
数值字段只枚举能区分 `> 0` / `< 10` / `== 0` 的边界值——这是穷举，
不是抽样：每个谓词在域内取遍了真和假。

## 为什么不只有这张表：阈值本身的边界

上表里 `empty_rate_high` 与 `overdue` 是薄壳算好的 Bool，**阈值不在域内**——
`fires_core` 把 `>` 写成 `>=` 时，如果薄壳正好也写错，6,400 条会一起对得上。
所以另有一张**阈值边界表**（`Parity.lean` 的 `-- lag --` 段）：

- 7 / 10 / 45 / 400 来自 `kind_threshold`（按周期逾期判定）；
- 90 / 365 来自 `LAG_WARN_DAYS` / `LAG_LONG_DAYS`（滞后分桶统计）；
- 每个阈值三个见证点 `limit-1 / limit / limit+1`，× 6 = 18 条结论。

实现侧只有一个比较点 `checks::exceeds_days`，两条路径都调它；`>` 写成 `>=`
会让 18 条里的 6 条当场翻面。`empty_rate` 的 `0.3` 不在这张表里：它是 f64 比较，
Lean 的 `decide` 判不了 `Float`，两侧没有共同的离散语义——那份边界由
`checks.rs` 的单测（`0.0 / 0.3 / 0.30001 / 1.0`）钉住。
-/

namespace Assay.Fires

/-- 字段对照的结论分类，与 `scoring::SchemaKind` 一一对应。 -/
inductive SchemaKind where
  | consistent
  | columnCount
  | fieldSet
  | namingOnly
  | noSample
  deriving DecidableEq, Repr

/-- 十项检查项，与 `checks::Kind` 一一对应。 -/
inductive Kind where
  | schemaCount
  | schemaFieldSet
  | schemaNamingOnly
  | allEmptyColumn
  | emptyRateHigh
  | stoppedUpdate
  | overdueClaim
  | descTooShort
  | noPreview
  | previewHeaderOnly
  deriving DecidableEq, Repr

/-- 规格侧的阈值：说明少于 10 字算过短。与实现的对账由 parity 门禁负责。 -/
def DESC_MIN : Nat := 10

/-- 「天数超过阈值」：严格大于，恰好等于不算。

与 `checks::exceeds_days` 是同一个语义的两份独立描述：这里只说规则该是什么，
不引用实现的常量；两侧在 6 个真实阈值 × 3 个见证点上逐条对账。 -/
def lagExceeds (days limit : Int) : Bool := days > limit

/-- 判定核心的纯事实：没有字符串、浮点、引用与 IO。 -/
structure PureFacts where
  schemaKind : SchemaKind
  allEmptyCols : Nat
  emptyRateHigh : Bool
  descLen : Nat
  hasPreview : Bool
  sampleRows : Nat
  stopped : Bool
  overdue : Bool
  deriving DecidableEq, Repr

/-- 全取 0 / false 的事实，作为下面几条边界定理的书写底座。 -/
def defaultFacts : PureFacts where
  schemaKind := .consistent
  allEmptyCols := 0
  emptyRateHigh := false
  descLen := 0
  hasPreview := false
  sampleRows := 0
  stopped := false
  overdue := false

/-- 规则应该是什么样。**唯一**的判定定义：十个分支，各自只看一个派生条件。 -/
def firesCore : Kind → PureFacts → Bool
  | .schemaCount, f => f.schemaKind == .columnCount
  | .schemaFieldSet, f => f.schemaKind == .fieldSet
  | .schemaNamingOnly, f => f.schemaKind == .namingOnly
  | .allEmptyColumn, f => f.allEmptyCols > 0
  | .emptyRateHigh, f => f.emptyRateHigh
  | .stoppedUpdate, f => f.stopped
  | .overdueClaim, f => f.overdue
  | .descTooShort, f => f.descLen < DESC_MIN
  | .noPreview, f => !f.hasPreview && f.sampleRows == 0
  | .previewHeaderOnly, f => f.hasPreview && f.sampleRows == 0

/-! ## 规格自身的边界性质

这几条不是重复实现，而是把「边界该落在哪」写成可读的命题：
对账能发现两侧不一致，发现不了「两侧一起写错」。 -/

/-- 说明长度的边界：9 字过短，10 字不过短。 -/
theorem desc_too_short_boundary :
    firesCore .descTooShort { defaultFacts with descLen := 9 } = true
    ∧ firesCore .descTooShort { defaultFacts with descLen := 10 } = false := by
  decide

/-- 没有样例就不可能有「只有表头」：后者要求先有样例。 -/
theorem preview_header_only_requires_preview (f : PureFacts) :
    firesCore .previewHeaderOnly f = true → f.hasPreview = true := by
  intro h
  by_cases hp : f.hasPreview
  · exact hp
  · simp [firesCore, hp] at h

/-- 「无样例」与「只有表头」是两回事，不可能同时命中。 -/
theorem no_preview_and_header_only_exclusive (f : PureFacts) :
    ¬ (firesCore .noPreview f = true ∧ firesCore .previewHeaderOnly f = true) := by
  intro ⟨h1, h2⟩
  by_cases hp : f.hasPreview
  · simp [firesCore, hp] at h1
  · simp [firesCore, hp] at h2

/-- 判定只依赖派生条件，不依赖数值的具体大小：`all_empty_cols` 3 和 300 同结论。 -/
theorem all_empty_column_ignores_magnitude (f : PureFacts) (n : Nat) (hn : n > 0) :
    firesCore .allEmptyColumn { f with allEmptyCols := n } = true := by
  simp [firesCore, hn]

/-- 阈值本身的边界：恰好等于不算超过（`>` 不是 `>=`），多一天才算。

六个阈值都是真实取值：7 / 10 / 45 / 400 按周期逾期，90 / 365 滞后分桶。
把 `>` 写成 `>=` 会翻掉每组的最后一条。 -/
theorem lag_exceeds_boundary_witness :
    (lagExceeds 6 7, lagExceeds 7 7, lagExceeds 8 7) = (false, false, true)
    ∧ (lagExceeds 9 10, lagExceeds 10 10, lagExceeds 11 10) = (false, false, true)
    ∧ (lagExceeds 44 45, lagExceeds 45 45, lagExceeds 46 45) = (false, false, true)
    ∧ (lagExceeds 399 400, lagExceeds 400 400, lagExceeds 401 400) = (false, false, true)
    ∧ (lagExceeds 89 90, lagExceeds 90 90, lagExceeds 91 90) = (false, false, true)
    ∧ (lagExceeds 364 365, lagExceeds 365 365, lagExceeds 366 365) = (false, false, true) := by
  decide

/-- 任意阈值都成立的形式：恰好等于阈值不算超过。 -/
theorem lag_exceeds_at_limit (limit : Int) : lagExceeds limit limit = false := by
  simp [lagExceeds]

end Assay.Fires
