# 公众号日报体检 · 上线交接单

> **给谁**：能登录 Hermes 服务器的同事。这份只管「照着敲」，每步都给命令和「做完的标志」。
> **原理 / 阈值依据**：看 [SCHEDULING.md](SCHEDULING.md)，别在这份里找。
> **边界**：本会话（AI）不碰生产服务器、不改 qunmind 配置、不碰密钥。下面所有命令都是同事在自己的登录会话里跑。

## 0. 三句话讲清这是个什么东西

1. 以前每天到点就把新闻发出去，发完才发现里面混了一年前的旧闻，或者多数条目只有标题。
2. 现在在发送前加一道安检：先给素材做体检，体检不过就先拦下来、叫人看一眼。
3. 安检只判断「这批数据可不可信」，不评新闻真假，也不写日报正文。

它是一道**旁路检查**，不是新起一个发报任务——原来的日报链路一点不动。

## 1. 现在卡在哪、谁做什么

| 角色 | 做什么 | 做完的标志 |
|---|---|---|
| AI（已交付） | 体检脚本、门禁脚本、三档阈值、CI 冒烟、本交接单 | 已完成 |
| 能登录 Hermes 的同事 | 确认定时器在哪、照第 3~5 节挂上、空跑一周 | `crontab -l` 能看到那一行 |
| 编辑 / 值班人 | 收到「拦截」通知时，看摘要决定补说明还是放行 | 值班群能收到通知文本 |

⚠️ **通知没接好之前，cron 只记日志、不要真的拦发报**。拦了却没人知道，比不拦更糟。

## 2. 开工前先确认两件事

### 2.1 现有日报的定时器在哪（别挂两遍）

同一个日报挂两遍会发两篇。先看现有链路是哪种：

```bash
# A. Hermes cron（本机 Hermes 服务）
hermes cron list 2>/dev/null | grep -i '日报\|report'

# B. qunmind 自己的调度配置
grep -n -A5 'daily_reports' /path/to/qunmind/config.toml

# C. systemd timer（服务器上）
systemctl list-timers | grep -i 'qunmind\|report'
```

三处最多只能有一处在发日报。门禁是旁路，只加一道检查。

### 2.2 确认 qunmind 二进制够新（最容易卡这一步）

`news-check.sh --export` 要调 qunmind 的 `export-items` 子命令，它是 2026-11-26 才进 qunmind `origin/main` 的（提交 `66db373`）。**旧构建不含它**，拿旧二进制跑会报「未知子命令」，看着像配置问题，其实是版本问题。先验：

```bash
/path/to/qunmind/target/release/qunmind --help | grep export-items
```

有输出 → 继续。没输出 → 更新后重建：

```bash
cd /path/to/qunmind && git fetch origin && git checkout origin/main \
  && cargo build --release -p qunmind
```

## 3. 本地先验收（别直接上 cron）

```bash
cd /path/to/assay

QUNMIND_BIN=/path/to/qunmind/target/release/qunmind \
QUNMIND_CONFIG=/path/to/qunmind/config.toml \
bash scripts/news-check.sh --export --gate -o out-news
```

**做完的标志**：看到 `GATE=PASS`。

若是 `GATE=UNTRUSTED`，先看提示里的具体原因：

- 「条目只有 0 条」→ `config.toml` 里可能没启用任何 `public_sources`；
- 「产物过期」→ 导出那步没成功，读到了上次的旧文件。

## 4. 挂上去（建议 07:55，日报 08:00 前 5 分钟）

```bash
55 7 * * * cd /path/to/assay && \
  QUNMIND_BIN=/path/to/qunmind/target/release/qunmind \
  QUNMIND_CONFIG=/path/to/qunmind/config.toml \
  bash scripts/news-check.sh --export --gate -o /path/to/assay/out-news \
  >> /var/log/assay-news-gate.log 2>&1
```

**做完的标志**：`crontab -l` 能看到这一行。

### 4.1 日志要轮转（别漏）

cron 每次把整段输出追加到同一个文件，不轮转一年后会长到几 MB。加一个 `/etc/logrotate.d/assay-news-gate`：

```text
/var/log/assay-news-gate.log {
    daily
    rotate 14
    missingok
    notifempty
    compress
}
```

保留 14 天，够覆盖观察窗口。

## 5. 退出码怎么处理

| 退出码 | 屏幕上的字 | 人话 | 对日报链路做什么 |
|---|---|---|---|
| `0` | `GATE=PASS` | 可发 | 什么都不用做，日报按原节奏发 |
| `1` | `GATE=BLOCK` | 先别发 | **空跑期先只记日志**；接好通知后：跳过本次推送，通知人确认 |
| `2` | `GATE=UNTRUSTED` | 这趟车本身坏了 | 跳过推送并报警：「体检没做成」和「素材有问题」是两回事，措辞别混 |

⚠️ 通知的原因和三个数散在摘要里，**不要只发最后 20 行**，截掉就丢了上下文。用第 6 节拼整段。

## 6. 通知文本怎么拼（不用装新脚本）

体检摘要和门禁结论在第 4 节的日志里已经齐了。下面这条命令只取**最后一次运行**的整段输出（每遇到一个新的「公众号日报体检」就丢掉前面所有内容），复制出来贴值班群即可：

```bash
LOG=/var/log/assay-news-gate.log
awk '/公众号日报体检 · /{buf=""} {buf=buf $0 "\n"} END{printf "%s", buf}' "$LOG"
```

贴出来长这样（`GATE=` 那行是关键：`PASS` 不用动，`BLOCK`/`UNTRUSTED` 叫人看一眼）：

```text
公众号日报体检 · 公众号日报（qunmind 条目）
条目 61 条 / 来源 9 个：ArXiv AI(15)、Hacker News(11)…
① 三个数
   说明不足：51 条
   超 90 天未更新：1 条
   一致性错位：0 条
③ 产物
   out-news/items.jsonl / summary.json / checks.txt / leaderboard.md
── 发报门禁 ──────────────────────────────────────────
GATE=PASS
可发报：61 条，抓取成功率 100.0%，一致性错位 0，超 90 天 1.6%。
```

> 脚本原文，保留不改。这个数后来改叫「样例覆盖率」（`withPreview / audited`），
> 与抓取是否成功无关，见 D56。

发到小满 / 二花的现有 WeCom 通道，还是先贴值班群人工转，由能登录的同事定。**本会话不内置 webhook、不读密钥、不代发消息。**

## 7. 观察窗口（先空跑一周）

1. **第 1 周**：门禁只记日志，不拦发报。每天看 `GATE=` 那一行和条目数。
2. **第 2 周**：确认零误拦后，才把 `1` / `2` 接到「跳过推送」。
3. **上线后**：盯 7 天；出现一次 `UNTRUSTED` 就去查上游，**不要直接放宽阈值**。

阈值校准办法和依据见 [SCHEDULING.md](SCHEDULING.md) 第三节。

## 8. 回滚（门禁是旁路，退起来很轻）

```bash
# 1) 注释掉第 4 节那一行 cron（别删日志）
# 2) 日报链路立刻恢复原样，不需要重启任何服务
# 3) 若要撤掉脚本本身：git revert <本 PR 的 squash commit>
```

脚本产生的 `out-news/` 在 `.gitignore` 的 `out-*/` 里，不会进 git；要清理直接删目录即可。

## 9. 明确不做的事

- 不评新闻真假：没有权威源，评了就是编。
- 不生成日报正文：门禁只回答「发不发」，写稿仍由 qunmind 日报链路负责。
- 不改生产配置、不读密钥：本会话只交付脚本与本交接单。

## 附：真实数据实测长啥样（2026-11-26，本机）

用 qunmind 现有配置文件读真实公共源，跑完整条链：

```bash
QUNMIND_BIN=/path/to/qunmind/target/release/qunmind \
QUNMIND_CONFIG=/path/to/qunmind/config.toml \
bash scripts/news-check.sh --export --gate -o out-news-real
```

实测 61 条 / 9 来源，样例覆盖率 100%，一致性错位 0，超 90 天 1/61 = 1.6%，`GATE=PASS`。
「说明不足」51/61 = 84%，**只提醒不拦**（拿它当门禁等于天天不发报）。

反向验证：同一批产物不改数据，只把时效阈值收紧到 1%（`GATE_MAX_LAG_RATIO=0.01`），
门禁立刻变 `GATE=BLOCK`、exit 1，并指出具体超标数。说明它真的在判数据，不是一律放行。

> `config.toml` 含凭据，实测时只传路径、未读取或打印内容。

## 10. 三套环境的差异与规避（2026-12-05 实测）

同一条命令在 macOS / CI / 服务器上失败的原因不一样，而且都不在代码里。
这张表的目标是：**照着复制就能过**，不用重新踩一遍。

| 差异 | macOS（本机） | CI（ubuntu-latest） | 服务器 | 规避 |
|---|---|---|---|---|
| shell 初始化报 `ERROR: GVM_ROOT not set` | 会。zsh 启动脚本里的 GVM 钩子在非交互 shell 下爆错，能直接打断命令 | 不会 | 不会 | `env -u GVM_ROOT /bin/zsh -c "cd <repo> && <原命令>"` |
| 拉 RustSec 库（`cargo deny`） | 直连 GitHub 报 `HTTP2 framing layer` | 正常 | 视出口而定 | `https_proxy=http://127.0.0.1:7890 cargo deny check` |
| `git push` | 同上，直连超时 | — | — | `https_proxy=http://127.0.0.1:7890 GIT_CONFIG_KEY_0=http.version GIT_CONFIG_VALUE_0=1 git push` |
| `tar` 打包 / 解包 | 会塞 `._*` 影子条目：5 个文件能数出 11 个，`verify-release --package` 的「孤儿文件」判定全是误报 | 不会 | 不会 | `COPYFILE_DISABLE=1 tar czf ...` / `COPYFILE_DISABLE=1 tar xzf ...` |
| Lean 4 内核 | 有（`~/.elan/bin/lean`，v4.27.0） | 由独立 `lean` job 的 setup 提供 | **未验证**——不要假设有 | 先 `command -v lean`；没有就跳过 `--prove`，只跑到封条 |
| 无头 Chrome（`verify-ui` / `a11y` / `ui-shots`） | 有（`/Applications/Google Chrome.app/...`） | 有 | 未验证 | 脚本找不到 Chrome 会 `exit 2`，那是「环境问题」，不是「门禁通过」 |
| `gh` CLI | 有且已登录 | token 注入 | 视部署 | 先 `gh auth status`，`verify-release` 缺它会 `exit 2` |
| 换行 | LF（由 `.gitattributes` 管） | LF | 在 Windows 上编辑过会变 CRLF | 复原用 `git checkout -- <file>`，别手改 |
| 中间产物 | `out-*` 一天堆十几个 | 每次干净 | 累积 | `just clean-out --keep out-hzdata-20261204`（默认 dry-run，`--yes` 才删） |

### 三条最容易误判的

1. **`cargo deny` 失败 ≠ 依赖有问题**。先看报错里有没有 `failed to fetch advisory database`；
   有就是网络，套代理重跑，别去动 `deny.toml`。
2. **`tar` 数出来多几个文件 ≠ 包被污染**。看文件名有没有 `._` 前缀；
   我们自己的 `pack` 是 Rust 写的，不会带这些。
3. **Lean 缺失时不要「假装证明了」**。`--prove` 是可选的：不加就停在封条（`⑥ 封条复核`），
   产出的审计包照样可交；加了但没装 Lean 会直接报错——那是**正确行为**，
   不要为了让链路跑通去注释掉证明步骤。

### 一条命令跑三平台共用的子集（36 道）

```bash
just check-local          # 跑子集，逐项打印耗时
just check-local --list   # 只看清单：哪些跑、哪些跳过、为什么跳过
```

判据不是「我觉得它能跑」，而是三条硬条件：**只用 bash / python3 / cargo**、
**不联网**、**不读平台专有路径、不依赖 Lean / Chrome / gh / tar 的影子文件行为**。
清单外用一张表写明理由，新增门禁不给归类时这条命令会直接红（`exit 2`）——
防止「新加了一道门禁，子集里悄悄少跑一道」这种事没人发现。

| 不进子集 | 理由 |
|---|---|
| `clippy` | 要编整个 workspace，本机预算 300 秒；CI 有独立 job |
| `deny` | 要联网拉 RustSec advisory 库，国内直连会挂在 HTTP2 framing |
| `proofs` | 要 Lean 4 内核，Windows / 服务器都不保证有（缺了是 exit 2，不是通过） |
| `gate-negative` | 破坏性用例依赖 tar 与 sed 细节；macOS 的 `._` 影子条目与 Linux 行为不同 |
| `verify-package-selftest` | 同上要 tar；同一个包在两平台数出来的文件数就不一样 |
| `offline-selftest` | 靠网络命名空间断网，macOS 没有对应的东西，三平台不可比 |
| `wasm-offline-selftest` | 要 `wasm32-unknown-unknown` target 与模型缓存，新环境得先装一轮 |

**Windows 两条路**（本仓库没有 Windows runner，所以务必按下面走，别硬试）：

1. **WSL2**（推荐，和 Linux 等价）：进 Ubuntu 发行版，`cd` 到仓库，直接
   `bash scripts/check-local.sh`。`env -u GVM_ROOT` 那一层不需要——那是 macOS
   zsh 启动脚本的 GVM 钩子；但**必须在 WSL 的文件系统里** clone（`/mnt/c/...`
   下跑 git 会带 CRLF，`.gitattributes` 管不到 checkout 之后被编辑器改过的文件）。
2. **GitHub Actions `windows-latest`**：目前 CI 只有 `ubuntu-latest`。要在
   Windows runner 上验，得先解决三件事——`just` 的安装（`extractions/setup-just`）、
   换行（`git config core.autocrlf false` 必须在 checkout 前生效，或在 job 里显式
   `git config` 后重跑受影响的门禁）、以及 `shasum` 不存在（用 `sha256sum` 或
   PowerShell 的 `Get-FileHash`，`VERIFY.md` 已给等价命令）。这三件没落地之前，
   Windows 只能靠 WSL2 覆盖。

```bash
brew install just cargo-nextest cargo-deny taplo typos-cli gh
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
```

Lean 4（可选，只影响 `--prove`）：

```bash
curl -sSf https://raw.githubusercontent.com/leanprover/elan/master/elan-init.sh | sh -s -- -y
```

装完自检（每条都该打印 `ok`）：

```bash
for t in just cargo-nextest cargo-deny taplo typos gh trunk; do
  printf "%s: " "$t"; command -v "$t" >/dev/null && echo ok || echo missing
done
```

## 11. 备份与恢复（2026-12-05 实做一次）

冻结快照和 `dist/` 一旦丢了，演示当天没法重建。这一节把「备什么、怎么恢复、
恢复完怎么算成功」写成能干完的步骤，并且**真跑过一遍**，耗时照实记。

### 11.1 三个备份单元，只有一个不可再生

| 单元 | 路径 | 体积 | 在 git 里吗 | 丢了怎么办 |
|---|---|---|---|---|
| 冻结审计包 | `dist/assay-audit-<日期>.tar.gz` | 1.3 MB（两个包） | **不在**（被 `.gitignore` 的 `dist` 覆盖，`git ls-files dist` 为空） | 只能重新抓数重跑，且要求上游当天还活着——**这是唯一不可再生的** |
| 仓库本体 | `.git` | 50 MB（`--mirror`） | 它就是 | 能从远端重拉；远端也没了就只能靠镜像 |
| 单份证据 | `web/evidence/`（1,000 个文件）、`web/reports/` | 随包 | 在 | `git checkout` 就回来 |
| 原始抓取 | `out-full/` 等 `out-*` | 每次跑批几十 MB | 不在 | 能重打包，但同样依赖当时的字节 |

结论：**真正要备的是 `dist/*.tar.gz`**；其余都能从 git 或重跑得到。
`out-*` 不备，因为它既大又能扔（`just clean-out`）。

### 11.2 备份命令（三条，别只做第一条）

```bash
git clone --mirror . /备份/assay.git                    # 2.1s / 50MB
cp dist/assay-audit-*.tar.gz /备份/                      # 1.3MB
shasum -a 256 dist/assay-audit-*.tar.gz > /备份/SHA256SUMS
```

第三行不是仪式：`dist/` 不在 git 里，**没有任何东西会替你发现它被改过或拷坏了**。

### 11.3 从零恢复（实测，三步走完 5 秒）

在一台没有原始工作目录的机器上：

```bash
git clone /备份/assay.git work && cd work               # 实测 2.4s
COPYFILE_DISABLE=1 tar xzf /备份/assay-audit-<日期>.tar.gz -C /tmp/drill   # 实测 0.1s
cd /tmp/drill/assay-audit-<日期> && shasum -a 256 -c MANIFEST.sha256       # 实测 0.11s
```

第三步的期望输出是 72 行 `OK`、零行不匹配（清单 73 个文件，不列自己）：

```bash
shasum -a 256 -c MANIFEST.sha256 | grep -c ": OK$"   # 应为 72
```

**这一步不需要装 Rust、不需要联网**——`shasum` 是 macOS / Linux 自带的。包里
的 `VERIFY.md` 也写了 PowerShell 版本。

恢复后还能跑与二进制无关的门禁（在克隆出来的 `work/` 里）：

```bash
python3 scripts/task-graph.py --check          # 实测 0.1s
cargo run -q -p assay-gates -- check-doc-facts # 实测 1.7s
```

后一条要装 Rust：判定已从 `scripts/check-doc-facts.sh` 迁进 `crates/gates/src/docfacts.rs`。
没有工具链的机器上，「恢复成功」只靠上面第三步的 `shasum -c`；这一条是额外机核。

### 11.4 「恢复成功」的判据（别用「文件都在」当判据）

1. `shasum -c` 全 `OK`——72/72；
2. `check-doc-facts` 的结尾**没有**这句警告：

   ```text
   ⚠ 未与真包对账：本机没有 dist/ 里那一份
   ```

   这句是**降级不是通过**：计数断言还在（73 文件 / 30 证据 / 30 数据集 / 671 定理），
   但「文档里的数字 ↔ 真包字节」那一段对账没了。看到它就说明 `dist/` 没恢复到位。

实测记录（2026-12-05，本机，克隆到 `/tmp/restore`）：上面两道门禁 `rc=0`，
并且**打印了那条警告**——因为演练时只恢复了 git，没恢复 `dist/`。这不是演练失败，
是演练正好演练出了「只备 git 不够」这件事。

### 11.5 这次演练**没**覆盖的

- **干净编译耗时没测**：`target/` 里有缓存，测出来的不是真数字。给人承诺
  「恢复要多久」时，把编译单独算，别把 5 秒当成端到端。
- **只演练了从本地 mirror 恢复**，没演练从 GitHub 远端拉。
- Lean / Chrome / `gh` 不参与恢复；缺了对应门禁会 `exit 2`，那是环境问题，
  不是通过（见第 10 节表格）。
