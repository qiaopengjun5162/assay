# 012 变异门禁的 `-p` 写死 `assay-core`，判定链搬进 judge 后 432 个变异体一个都没生成

## 现象

PR #402（`feat/judge-crate` → `refactor/raw-table`）推上去之后，CI 的 mutants 8 个分片与
「判定（合并各片结果）」job 全部红，**7~25 秒**就结束，退出码 2：

```text
mutants · 分片 0/8      fail    9s
mutants · 分片 1/8      fail    25s
mutants · 分片 2/8      fail    11s
mutants · 分片 3/8      fail    10s
mutants · 分片 4/8      fail    7s
mutants · 分片 5/8      fail    13s
mutants · 分片 6/8      fail    17s
mutants · 分片 7/8      fail    8s
mutants · 判定（合并各片结果）  fail    10s
```

run id `48470879481`。同一次 run 里其余 job（rust / coverage / lean / msrv / rule-parity /
pr / commits / docs / 密钥扫描 / changes）全绿。

分片日志里的报错是**取样范围自检**，不是变异存活：

```text
取样范围有问题：
  fingerprint.rs（judge/src 或 core/src）既不在 examine_globs 也不在 EXCLUDED：新模块要不要进变异门禁必须显式决定
  hzdata.rs（judge/src 或 core/src）既不在 examine_globs 也不在 EXCLUDED：……
  measure.rs（judge/src 或 core/src）既不在 examine_globs 也不在 EXCLUDED：……
  source.rs（judge/src 或 core/src）既不在 examine_globs 也不在 EXCLUDED：……
  zj.rs（judge/src 或 core/src）既不在 examine_globs 也不在 EXCLUDED：……
##[error]Process completed with exit code 2.
```

## 影响面

**未出仓库**：PR 没合、没发版、冻结产物（`web/`、`web/evidence/`、`out-full/`）一个字节都没动。

真正的影响面在门禁本身：修掉范围守卫之后，**这道门禁本来会一路绿着继续空转**——
它守的判定逻辑（阈值登记表 `checks.rs`、字段分类与问题分 `scoring.rs`、数字护栏
`guard.rs`、PII 脱敏 `redact.rs`、产物清单 `bundle.rs`）已经整块搬进 `crates/judge`，
而命令只对 `assay-core` 造变异体。实测（`cargo mutants --list`，秒级、不编译）：

| 命令 | 变异体总数 | 其中 `crates/judge` |
|---|---|---|
| `-p assay-core` | 543 | **0** |
| `-p assay-core -p assay-judge` | 975 | 432 |

432 / 975 = 44% 的变异体此前从未生成过。若这次没有那道范围守卫先红，这 44% 会继续
无人看守，而杀死率、存活上限、白名单三条判定都只看「跑出来的那些」，全部照旧成立。

## 根因

链条四步，每步都指向具体位置：

1. 判定链搬进 `assay-judge`（D122–D125）之后，`.cargo/mutants.toml` 的
   `examine_globs` 跟着改成了 `crates/judge/src/*.rs`，**但命令没有**：
   `scripts/check-mutants.py` 的 `mutants_cmd()` 第 744 行写死
   `cmd = ["cargo", "mutants", "-p", "assay-core", "--output", out_dir]`。
2. cargo-mutants 只对 `-p` 选中的包造变异体；`examine_globs` 是**选中包之内**的文件过滤器，
   选中包之外的文件它不报错、不警告，只是安静地不碰。
3. `in_scope()` 的范围守卫按**文件名**核对（`scoped = {Path(g).name for g in globs}`，
   `actual` 扫 `crates/judge/src` 与 `crates/core/src` 两个目录），所以「judge 的文件登记了」
   与「judge 的文件会被变异」在这道守卫眼里是同一件事——它查不出第 1 步。
4. 搬进 judge 的 5 个模块（`measure` / `fingerprint` / `source` / `zj` / `hzdata`）没人登记去留，
   范围守卫才红。这一红是**运气**：它拦住的是「5 个模块没表态」，而不是「9 个已表态的模块没被变异」。

附带一根因：`.cargo/mutants-survivors.txt` 的键带路径（`crates/core/src/checks.rs: …`），
`checks.rs` / `guard.rs` / `policy.rs` 搬走之后那 9 条键整批过期——过期条目是硬红，
所以修完 `-p` 还必须同步改这 9 条路径。

## 修复

- `.cargo/mutants.toml`：把 `crates/judge/src/measure.rs`、`fingerprint.rs`、`source.rs`
  三条登记进 `examine_globs`（判定字段的测量 / 证明与实时对账的指纹 / 跨平台产物契约），
  各带理由；`zj.rs` 与 `hzdata.rs` 进 `EXCLUDED`，理由写清它们是平台字段路径、
  由各自模块单测与 `source_contract` 逐字节同源守（同 core 侧 `hzdata_source` / `news_source` 的处理）。
- `scripts/check-mutants.py`：
  - 新增 `MUTATE_PACKAGES = ("assay-core", "assay-judge")`，`mutants_cmd()` 按它拼 `-p`；
  - 新增 `package_problems()`，逐条核对 `examine_globs` 里的路径属于哪个包
    （读 `crates/<crate>/Cargo.toml` 的 `[package].name`）、那个包在不在 `MUTATE_PACKAGES` 里，
    并接进 `in_scope()`——**这一条是根治**：以后再搬模块而忘了改 `-p`，`--static` 秒级就红；
  - `EXCLUDED` 补 `zj.rs` / `hzdata.rs`。
- `.cargo/mutants-survivors.txt`：`checks.rs` / `guard.rs` / `policy.rs` 的 9 条键
  `crates/core/src/…` → `crates/judge/src/…`。

为什么在这一层修而不是下游兜住：白名单与上限都是「跑完之后」的判定，
拿它们兜不住「根本没跑」；唯一能兜住的是**跑之前**核对「登记的对象都在被选中的集合里」。

## 防复发

- `package_problems()` 挂在 `scripts/check-mutants.py` 的 `in_scope()` 里，
  `just mutants` 与 CI 的每个分片入口都会先过它（分片入口也调 `in_scope`，
  这就是这次 8 片同时红的原因）。
- 负向探针在 `--selftest`：「登记了却没选上的包要红」与「两个入口的 `-p` 都要带全」两例，
  实测 21 例全绿。
- **`just mutants` 不在 `just check` 里**（比其余门禁慢两个数量级），所以本地 `just check` 绿
  覆盖不到这条。CI 里它是独立必跑 job；本地改了判定逻辑或补测试后手动跑一次。
  `just mutants` 跑不动时，先用 `./scripts/check-mutants.sh --static`（秒级）确认范围与包选择。

## 证据

- `cargo mutants -p assay-core --list | grep -c .` = 543、`grep -c crates/judge` = 0；
  `cargo mutants -p assay-core -p assay-judge --list` 分别为 975 / 432（2026-12-10 本机实测）。
- `./scripts/check-mutants.sh --static` → 「静态校验通过：22 个模块在闸门内，20 个显式排除且理由都够长」。
- `./scripts/check-mutants.sh --selftest` → 21 例全绿，含新增的「包覆盖」「包选择（本地整轮 / CI 单片）」。
- CI run `48470879481`：mutants 8 片 + 判定 job 全红（7s / 8s / 9s / 10s / 10s / 11s / 13s / 17s / 25s），
  其余 job 全绿。
- 整轮变异的实测存活条数见 PR #402 的描述（本次修复后重跑）。
- 修完 `-p` 后的整轮实测（本地 5 片，`--jobs 8`）：880/902 杀死（97.6%，地板 90%），不可编译 73，
  存活 22 条（错过 13 + 超时 9）。门禁据此报三条：`source.rs` 的默认 `api_label` /
  `declared_fields` 两条**未登记存活**（本轮新纳入取样的模块），以及 `guard.rs` 的 `+= with -=`
  **白名单过期**（`i -= 1` 在 `i = 0` 时 usize 下溢 panic，确定性杀死，不是 `drift.rs` 那种来回摆）。
- 前两条按裁决口径**补断言**而不是登记：`api_label` 会原样写进 `evidence.json` 的 `api` 字段
  （产物谎报来源，12-05 修过同类的 hzdata 错误）；`declared_fields` 从 `None` 变 `Some(vec![])`
  会让「声明」变空，schema 对照从重言式变成「全部缺失字段」——同一个数据集的结论悄悄变错，
  而报告照常生成。定向复跑 `cargo mutants -p assay-judge -F 'source\.rs'`：26 个变异体
  23 caught / 3 unviable / **0 missed**。第三条删掉白名单那一行 → 17 键；补完后本轮
  存活 20 条 / 17 键（`guard` 的 `+= with *=` 三处与 `drift` 两处各归一键）。
