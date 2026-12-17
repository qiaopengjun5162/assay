# 011 · 新增两道门禁只登记了三处，`just check` 其实会红；门禁全表手写漂移了两轮

## 现象

上一轮给实时取数代理接线时新增了两道门禁（`task-graph-web`、`check-proxy-parity`），
登记了 `Justfile` 的 `gates`、`scripts/gate-negative.sh` 的覆盖登记表、`AGENTS.md` 与
`invariants.toml`，单条门禁实跑全绿，于是判定「接线完成」。实际漏了两处：

```
$ python3 scripts/gate-timing.py --selftest
✗ 这些门禁没有显式预算，只剩默认值：task-graph-web、check-proxy-parity
rc=1

$ bash scripts/check-local.sh --dry-run
未归类：task-graph-web —— 新门禁必须表态：进子集（ALLOW）还是写明理由跳过（SKIP）
未归类：check-proxy-parity —— 新门禁必须表态：进子集（ALLOW）还是写明理由跳过（SKIP）
rc=1
```

`just check` 的第一行就是 `python3 scripts/gate-timing.py --selftest`，所以整条闸门
当时是红的——只是没人跑它。（上面两段是当时的实录；计时器已于 2026-12-14 搬进 Rust，
同一条命令现在是 `cargo run -q -p assay-gates -- gate-timing --selftest`，见 D154。）

同一时刻 `docs/ARCHITECTURE.md` 第 5a 节「门禁全表」写着：

```
## 5a. 门禁全表（`just check` 54 项）
```

实际 `gates` 是 57 项，表里还缺 4 个名字：`check-policy`、`check-main-selftest`（这两道
**不是这一轮加的**，说明这张表已经漂移了至少两轮）、`task-graph-web`、
`check-proxy-parity`。

## 影响面

- **未出仓库**：没有合并、没有发版、没有产物受影响，坏的是「门禁体系的自我描述」。
- 真正的损失是判断依据：上一轮把「单条门禁实跑绿」当成了「接线完成」，而
  `just check` 整体是红的。下一个 agent 读到「已接线」会直接往下走。
- 读者侧：按 5a 那张表去找 `check-policy` 会找不到，会以为这道门没人跑。

## 根因

1. **「新增一道门要同时进五处」这条规矩只写在散文里**（`ARCHITECTURE.md` 5a 末尾），
   没有任何机器核它。五处是：`gates`、`gate-negative.sh` 的 `GATES` 表、
   `gate-timing.py` 的 `BUDGET_S`（预算表现已搬进 `crates/gates/src/gatetiming.rs` 的
   `BUDGETS`，见 D154）、`check-local.sh` 的 ALLOW/SKIP、`ci.yml`。
2. **五处里只有两处会在漏登记时变红**（`gate-timing --selftest` 与
   `check-local --dry-run`），而这两条命令**都不在 `gates` 里**——它们是元门禁，
   只有跑 `just check` 整体或手动跑才会暴露。上一轮只跑了单条门禁，所以全绿。
3. **5a 那张表是手抄的**：`gates` 增删门禁不会让文档红，标题里的项数与表格里的名单
   都不会自动跟上。这与 010 号事故同一类：手写一份「看起来对」的副本，真值在别处。

## 修复

- 补齐两处漏登记：`scripts/gate-timing.py` 的 `BUDGET_S` 加两条（各 10s），
  `scripts/check-local.sh` 的 `ALLOW` 加两条（都是纯读文件、跨平台可跑，没有跳过理由）。
- 补第五处：`ci.yml` 在「任务图自检」旁加 `web-task-graph.py --check` 与
  `check-proxy-parity.py` 两步。
- 新增 `scripts/check-gate-doc.py`（2026-12-10 已搬进 `crates/gates/src/gatedoc.rs`）：
  `docs/ARCHITECTURE.md` 5a 的标题项数、正文项数、
  表格第二列的名字集合，与 `Justfile` 的 `gates` **双向**对账（漏列 / 幽灵名字 / 数字
  漂移 / 标题丢失四类都红）。只认表格第二列，节内散文里的反引号（`crates/web/dist`、
  `scripts/gate-negative.sh`）不算门禁名。
- 5a 标题与正文改成 58 项（加了 `check-gate-doc` 自己），表格补上缺的 4 个名字。
- `Justfile` 里 `check-local` 注释手写的「那 36 道」也一并去掉（实际 40 道，脚本内部
  是 `${#ALLOW[@]}` 现算的，只有注释在抄）。

## 防复发

- `check-gate-doc` 进 `gates`（五处登记齐全），`--selftest` 造五类坏样本必须全红；
  真文档上另做过两次负向实测（改标题数字、删一个名字）都是 rc=1，还原后 rc=0。
- `gate-timing --selftest` 仍在 `just check` 第一行：漏预算会让整条闸门红。**这一条
  只在跑 `just check` 时生效**——所以「接线完成」的判据必须是 `just check`，不能是
  「新门禁单跑绿」。
- 自动化不了的：五处登记里 `ci.yml` 那处没有门禁核（CI 配置不便自检），靠 review。
  判据是「这道门在 CI 里有没有对应 job」——漏了的后果是本地绿、CI 不跑，退化成
  「只在本机存在的门」。

## 证据

- 修复前：`python3 scripts/gate-timing.py --selftest` rc=1、
  `bash scripts/check-local.sh --dry-run` rc=1（输出见「现象」）。
- 修复后：`gate-timing --selftest` rc=0、`check-local --dry-run` rc=0、
  `check-local --selftest` rc=0、`check-gate-doc` rc=0（58 项一致）、
  `check-proxy-parity` rc=0 + `--selftest` 13 组通过。
- 静态对账：`gates` 58 项 ↔ `gate-negative.sh` 登记表 58 项，双向差集为空。
- 未验证：`just check` 整体未跑（要 `just web` 构建前端产物），本轮只跑了受影响的
  单条门禁。
