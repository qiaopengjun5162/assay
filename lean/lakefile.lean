import Lake
open Lake DSL

-- 规格与对账用的 Lean 工程。刻意不依赖 Mathlib / Batteries / aesop：
-- 这份规格只描述十个 Bool 判定，引入任何依赖都只会让「验证」多一份它自己的信任假设。
-- 无依赖也让 `lake build` 在断网环境里能跑完（会场没网时同样要能复核）。
package «assay-rules»

@[default_target]
lean_lib FiresSpec

-- 穷举对照表的生成器：把规格在全部输入组合上的求值结果打印成 CSV，
-- 由 just check-rule-parity（crates/gates/src/ruleparity.rs）交给 Rust 侧逐行比对。
-- 它进 default_targets，`lake build` 才会连生成器一起类型检查。
@[default_target]
lean_exe parity where
  root := `Parity
