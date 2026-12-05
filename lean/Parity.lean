import FiresSpec

/-!
# 穷举对照表生成器

把 `FiresSpec.firesCore` 在纯事实域全部组合上的求值结果打印成 CSV，
由 `scripts/check-rule-parity.py` 交给 Rust 侧逐行比对（规格 vs 实现）。

域的定义与理由见 `FiresSpec.lean` 头部：640 组输入 × 10 条规则 = 6,400 行。
这里**只**调用规格，不重新写判定——生成器自己判一遍就成了第三份实现。
-/

open Assay.Fires

def schemaKinds : List SchemaKind :=
  [.consistent, .columnCount, .fieldSet, .namingOnly, .noSample]

def allKinds : List Kind :=
  [.schemaCount, .schemaFieldSet, .schemaNamingOnly, .allEmptyColumn, .emptyRateHigh,
   .stoppedUpdate, .overdueClaim, .descTooShort, .noPreview, .previewHeaderOnly]

/-- 稳定的标识串。Rust 侧按它还原枚举，改名会当场对不上（这正是要的）。 -/
def schemaName : SchemaKind → String
  | .consistent => "consistent"
  | .columnCount => "column-count"
  | .fieldSet => "field-set"
  | .namingOnly => "naming-only"
  | .noSample => "no-sample"

def kindName : Kind → String
  | .schemaCount => "schema-count"
  | .schemaFieldSet => "schema-field-set"
  | .schemaNamingOnly => "schema-naming-only"
  | .allEmptyColumn => "all-empty-column"
  | .emptyRateHigh => "empty-rate-high"
  | .stoppedUpdate => "stopped-update"
  | .overdueClaim => "overdue-claim"
  | .descTooShort => "desc-too-short"
  | .noPreview => "no-preview"
  | .previewHeaderOnly => "preview-header-only"

def row (k : Kind) (f : PureFacts) : String :=
  s!"{schemaName f.schemaKind},{f.allEmptyCols},{f.emptyRateHigh},{f.descLen},\
     {f.hasPreview},{f.sampleRows},{f.stopped},{f.overdue},{kindName k},{firesCore k f}"

/-- 数值字段只取能区分谓词真假的边界见证：
`all_empty_cols` 用 0 / 1 区分 `> 0`，`desc_len` 用 9 / 10 区分 `< DESC_MIN`，
`sample_rows` 用 0 / 1 区分 `== 0`。 -/
def inputs : List PureFacts :=
  schemaKinds.flatMap fun s =>
    ([0, 1] : List Nat).flatMap fun ae =>
      [false, true].flatMap fun er =>
        ([9, 10] : List Nat).flatMap fun dl =>
          [false, true].flatMap fun hp =>
            ([0, 1] : List Nat).flatMap fun sr =>
              [false, true].flatMap fun st =>
                [false, true].map fun od =>
                  { schemaKind := s, allEmptyCols := ae, emptyRateHigh := er, descLen := dl,
                    hasPreview := hp, sampleRows := sr, stopped := st, overdue := od }

def main : IO Unit := do
  IO.println "schema,all_empty_cols,empty_rate_high,desc_len,has_preview,sample_rows,stopped,overdue,kind,verdict"
  for k in allKinds do
    for f in inputs do
      IO.println (row k f)
