# 006 · 无障碍门禁用 `echo "$dom" | grep -q` 判据，被 SIGPIPE 判成假红

## 现象

2026-12-08 的 PR #354（只改了一个测试函数名）在 `wasm` job 第 14 步
「无障碍扫描（axe-core，七个视图，含负向自测）」失败，job 日志第 1099–1100 行：

```
scripts/a11y.sh: line 284: echo: write error: Broken pipe
!! checks（light）渲染出未替换的占位符（Leptos 里把 {var} 写进了字符串字面量）
```

紧挨着的下一档 `checks [dark]` 输出 `stray_placeholders=0`，全部 18 档
（9 视图 × 亮暗）的 `violations` 都是 0。也就是说：**门禁指控的那个缺陷并不存在**，
报出来的那一行是这条判据自己产出的。

## 影响面

- `wasm` job 一旦在第 14 步红，后面 7 步全部 skipped（390px 溢出、布局几何、缩放、
  主题矩阵、poppler、打印、分享卡片）——**红一条，七条不跑**，PR 看起来是「前端有问题」。
- #354 的改动只在 `#[cfg(test)]` 里，`wasm` 产物逐字节不变：主干 `0a137d81` 的同一 job
  （`147067720914`）第 14 步是 success。
- 这次触发只是运气：同一段脚本在主干上是绿的。真正的影响是**这套门禁随时可能随机红**，
  而每次假红都要重跑一整轮 CI（`mutants` 8 分片 20–30 分钟）。

## 根因

`scripts/a11y.sh` 的判据长这样（282–284 行）：

```bash
if ! echo "$dom" | grep -q '^violations=0$'; then
  fail=1
fi
if ! echo "$dom" | grep -q '^stray_placeholders=0'; then
```

脚本第 13 行是 `set -euo pipefail`。这条管道有三步：

1. `grep -q` 命中后**立刻退出**，管道读端关闭；
2. `echo` 还在往管道里写剩下的字节，收到 `SIGPIPE`，bash 内建 `echo` 打印
   `write error: Broken pipe` 并返回 141；
3. `pipefail` 让整条管道的状态取最后一个非零 → 141，`!` 反转成真 → 进入分支 → `fail=1`。

于是判据的含义从「文本里有没有这一行」变成了「**echo 有没有被 grep 打断**」。
`$dom` 小于管道缓冲（Linux 64 KiB）时 echo 一次写完、不阻塞，永远是绿的；
一旦超过，命中行只要不在最后一块，就必然误判。

复现（粘贴即可，不依赖仓库里任何文件）：

```bash
bash -c 'set -uo pipefail; s="$(printf "violations=0\n"; seq 1 60000)";
  echo "bytes=${#s}";
  if echo "$s" | grep -q "^violations=0$"; then echo "判为匹配";
  else echo "判为不匹配(假红) rc=$?"; fi'
```

输出 `bytes=348906` 之后是 `判为不匹配(假红) rc=141`——141 就是 SIGPIPE。
把 `seq 1 60000` 去掉（只剩一行）则打印「判为匹配」。

同一写法在本文件里还有 4 处（281 / 288 / 293 / 300 行）。其中 281 行的分支**只置
`fail=1` 不打印任何东西**，所以它假红时日志里连一句话都没有——#354 只看到 284 行那句，
是因为 `stray_placeholders=0` 出现的位置刚好让 grep 读得比 echo 写得慢一点。

## 修复

`scripts/a11y.sh`：判据改成**读文件，不读管道**。

- 每档 dump 完 `printf '%s\n' "$dom" > "$domf"`，之后 5 条判据都 `grep ... "$domf"`；
- 负向自测的 `$probe` 同样落 `$probef`，失败时 `head -20 "$probef"`；
- 两个临时文件在脚本开头 `mktemp`、`trap ... EXIT` 清理；
- **正则一个字没动**（`^violations=0$`、`^stray_placeholders=0`、`===== DONE`、
  `^panel=ok$`、`^$probe=ok$` 全部原样）——这次改的是取文本的方式，不是判据。

顺带加了一行日志 `dom_bytes=$(wc -c < "$domf")`：下一次谁再红，能直接看出是哪一档胖了。

## 防复发

- 本地实跑 18 档全部绿，`dom_bytes` 4,316–4,790 字节，退出码 0。
- CI 日志现在逐档印 `dom_bytes`：判红时第一眼看它有没有接近 64 KiB，再决定是查页面还是查脚本。
- **同一写法在别的门禁脚本里仍然存在**：`ui-zoom.sh:612-616`、`ui-theme.sh:452-457`、
  `ui-shots.sh:240`、`verify-ui-keys.sh`、`web-budget.sh` 都有 `echo "$x" | grep -q`
  加 `pipefail`。这几处的 `$dom` 都被 `awk` 裁到探针标记之间（几百字节到几 KB），
  眼下不会撞上，所以本轮**没有**顺手改它们——但这不是「不会犯」，是「暂时没撞上」。
  真到了几百 KB 的那天，按本文件的办法改，不要改判据。
- 自动化不了的：管道缓冲的大小取决于内核与 libc，本地跑不出来（本地 4.8 KB 永远绿）。
  这条只能靠「判据不读管道」这条写法约束自己，`gate-negative` 也测不出它。

## 证据

- 失败的 job：run `47945626407` / job `147070237948`，步骤见 `.github/workflows/ci.yml:598-599`。
- 日志第 1099–1100 行（EPIPE 与假报紧邻）、同一 job 内其余 17 档 `violations=0`。
- 主干同步骤 success：run `47939062239` / job `147067720914`。
- 复现与修法验证：上面那段可粘贴命令（348,906 字节判红、`rc=141`）；修法用
  `mktemp` 落文件后同一组正则四例全对（整行 / 行首前缀 / 子串 / 反例）。
- 修复后本地：`bash scripts/a11y.sh --selftest` → `rc=0`，18 档，`dom_bytes` 最大 4,790。
