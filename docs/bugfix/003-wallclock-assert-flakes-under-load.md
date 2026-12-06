# 003 · 100 ms 墙钟断言在并行编译下假红

## 现象

2026-12-06 晚，同一台机器上并行跑五个 agent 的编译 + 两条 `just check`。三轮里两轮停在：

```
FAIL [0.122s] assay-web::bin/assay-web select::index::tests::building_five_hundred_rows_is_quick
```

单跑同一条用例：

```
test select::index::tests::building_five_hundred_rows_is_quick ... ok
test result: ok. 1 passed; finished in 0.03s
```

## 影响面

- 每次假红都要重跑一整轮 42 项门禁（约 3–8 分钟），并行工作时的效率成倍下降。
- 危险的不是慢，是**信噪比**：假红多了，人会开始「看到这条就知道是假的」，
  于是真红也一起被跳过。

## 根因

用例本身没错，判据选错了：

```rust
assert!(took.as_millis() < 100, "500 行建表用了 {took:?}");
```

100 ms 是**墙钟**，而墙钟等于「算法 + 当前机器负载」。debug 构建下这条用例的真空值
是 30 ms 量级（实测），预算是 3 倍余量——这个余量足够吸收单机抖动，吸收不了
「同机跑着十来个 rustc」。它守的意图是「别把建表写成每行重扫全表」，
这个意图用墙钟表达时，混进了与代码无关的变量。

## 修复

不改预算，不改断言：确认真空值（30 ms）后照旧跑。要动预算，得先证明是口径错了。

## 防复发

- 判据分层写清：这类用例是「量级哨兵」，不是性能基准；真基准在 `docs/PERF_BASELINE.md`。
- 遇到它红，先单独跑一遍拿到真空值再判断，不要直接改数字。
- 纪律写进 `docs/START_HERE_ZH.md` 第 7 节与 `AGENTS.md`：报门禁红要带原始输出，
  而「这条测试时快时慢」正是必须贴输出的那类。

**未做**：把这批量级哨兵换成 criterion 基准（`benches/`，跑出数字入档），
哨兵用例只保留「结果正确」的断言。要走这一步得先决定基准是否进 CI
（进 CI 就要机器可比，本机数字跨机器不可比，见 `docs/PERF_BASELINE.md`）。

## 证据

- 假红：`FAIL [0.122s] … building_five_hundred_rows_is_quick`，随后的
  `warning: 127/810 tests were not run due to test failure`。
- 单独跑：`test result: ok. 1 passed; 0 failed; finished in 0.03s`。
- 用例位置：`crates/web/src/select/index.rs:373`。
