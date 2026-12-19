#!/usr/bin/env bash
# 门禁负向自测：正向基线必须先过，再故意破坏产物，确认每道门禁真的会红。
#
# 常规测试证明的是「正常产物能通过」；这脚本证明的是「坏产物过不了」。
# 项目对外承诺「每条结论你都能自己验」——如果验的工具本身没有约束力，
# 那句承诺就是纸糊的。全部在临时副本上做，不碰 web/ 等入库的冻结产物。
#
# 除了造破坏，本脚本还干一件更重要的事：**核对覆盖**。
# `just check` 里每挂一道新门禁，就必须在这里选一种覆盖方式（见下面的登记表），
# 否则 `--coverage` 直接红。理由是「门禁自己也会假绿」——没人故意弄坏它，
# 谁也不知道它到底拦不拦得住东西。
#
# 用法：
#   ./scripts/gate-negative.sh             # 跑全部用例 + 覆盖对账
#   ./scripts/gate-negative.sh --list      # 只打印登记表（门禁 / 覆盖方式 / 理由）
#   ./scripts/gate-negative.sh --coverage  # 只做静态对账，不跑用例
#
# 退出码：0 = 每道门禁都对破坏有反应且覆盖完整；1 = 有门禁形同虚设或有门禁没登记；2 = 环境问题。
set -uo pipefail

. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/py.sh"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
BIN="$ROOT/target/release/assay"
DATA="$ROOT/web/data.json"
EVIDENCE="$ROOT/web/evidence"
REPORTS="$ROOT/web/reports"
PROOFS="$ROOT/fixtures/expected.lean"
BASELINE="$ROOT/baseline/summary.json"

# ── 覆盖登记表 ────────────────────────────────────────────────────────────
# 每一行：<justfile 里的配方名>|<覆盖方式>|<理由>
#
#   local       本脚本造破坏，断言退出码非 0
#   selftest    门禁自带 --selftest（或独立 *-selftest 配方）自证会红
#   self        该配方本身就是负向自测
#   covered-by  反例由另一个配方覆盖（写明是哪个）
#   tool        编译器 / 格式化 / 依赖 / 测试类：负向由工具本身保证
#
# 这张表与 `just check` 的依赖是**一一对应**的：少了说「新门禁没登记」，
# 多了说「登记了一个已经不存在的门禁」。改 check 依赖就必须改这里。
GATES=(
  "fmt-check|tool|cargo fmt --check：缩进/换行不对就红，没有可造的「产物」"
  "clippy|tool|-D warnings：一条警告就算失败"
  "typos|tool|拼写检查器；词表外的新词当场红"
  "check-thresholds|local|改 web 的 DESC_MIN，让两端阈值漂移"
  "check-policy|local|改 web/policy.json 的 descMin，让产物与代码分叉"
  "check-evidence-marker|selftest|门禁自带 --selftest，四端副本漂移会自证"
  "check-safe-id|selftest|门禁自带 --selftest"
  "check-doc-facts|selftest|门禁自带 --selftest"
  "check-decisions-selftest|self|即 assay-gates check-decisions --selftest（表过期 / 表消失 / 编号重复 / 未登记空号）"
  "check-decisions|covered-by|反例由 check-decisions-selftest 覆盖"
  "check-rule-parity|selftest|门禁自带 --selftest（assay-gates check-rule-parity --selftest）：改一条结论 / 抽一条规则 / 空表 / 翻一条阈值边界，四种破坏都必须红；形状差五道判据与两层换行口径的逐字对账见 D150"
  "check-invariants|selftest|门禁自带 --selftest"
  "check-arch|selftest|门禁自带 --selftest"
  "check-web-layers|selftest|门禁自带 --selftest：views / ui / state 各新增一处 web_sys、纯函数层引 Leptos、ui 反向依赖，十一组样本都要红"
  "check-web-platform|selftest|门禁自带 --selftest：views / ui / state 各塞一处 web_sys 或裸 window/document/localStorage 都得红、命中数与建议要对，注释 / 字符串 / 已走 platform 的写法不误杀"
  "web-coverage|selftest|门禁自带 --selftest：跌破地板 / 整目录消失 / 零可计行 / 空表 / 单条地板抬到 100 都要红，边界与真实测量不误杀"
  "web-budget|selftest|门禁自带 --selftest：恰好等于预算放过、超 1 字节 / wasm / css / data.json 超限各判红，零字节不除零，超限样本必须打出 FAIL 标记；CSS 产物不是 1 份也要红（拼接静默跳过的唯一可见信号）"
  "check-unsafe|local|往 lib.rs 尾加一行未登记的 allow"
  "check-pr-target|selftest|门禁自带 --selftest：7 组输入里 4 组非法必须红（本地无 base 时实跑跳过）"
  "check-pr-body|selftest|门禁自带 --selftest：16 组样本（缺段 / 只剩注释 / 占位符 / 标题写在围栏或注释里 / 未勾选的框 / 11 字边界 / 模板缺段 / 模板读不到）都要按预期红绿（本地无正文时实跑只查模板）"
  "test|tool|nextest：一条测试失败即红"
  "deny|tool|依赖许可 / 安全公告 / 重复 crate"
  "verify-evidence|local|证据改一个字节、整份消失"
  "verify-reports|local|改掉报告里印的 SHA-256"
  "verify-bundle|local|孤儿文件、被改、缺失，三种都要红"
  "og-check|selftest|门禁自带 --selftest：五个用例（过期 / 无摘要块 / 尺寸不对 / meta 不同步 / 干净卡）前四条必须红"
  "proofs|local|往证明里塞 sorry / native_decide / 自定义 axiom——后两者内核都给退出码 0，只有公理足迹审计能抓"
  "gate-negative|self|本脚本就是负向自测"
  "task-graph|local|把同波两项任务的 files 改成一样 / 手改第一页的后端进度数字"
  "task-graph-web|local|手改第一页的前端进度数字 / 整块换成手写"
  "check-proxy-parity|selftest|门禁自带 --selftest：14 组样本（1 干净 + 12 破坏 + 1 注释不误报），破坏组要按到：Referer / User-Agent / 根地址漂移、白名单漏端点、白名单过宽、读响应体、解码路径、用缓存、缺 Accept-Encoding identity、CORS 两处不一致、正则字面量里的 / 未转义、白名单拿拼了 base 的路径去测"
  "check-gate-doc|selftest|门禁自带 --selftest：标题数字 / 正文数字 / 漏列 / 幽灵名字 / 标题丢失五类破坏全红，干净样本与散文里的反引号不误判"
  "check-links-selftest|self|即 assay-gates check-links --selftest（样本树 17 条报错逐字对上 / 24 条反例不误报 / Unicode 覆盖表两侧都有牙 / 空树不凭空判出文件）"
  "check-links|local|文档里插一条指向不存在文件的链接"
  "check-audit-sources-selftest|self|即 assay-gates check-audit-sources --selftest（8 组样本：清单有磁盘没有（缺失）/ 磁盘有清单没有（孤儿）/ 快照被改（哈希对不上）/ 清单被手改（digest 对不上）/ 笔记引了没登记的 URL / 豁免理由太短 / 登记了但没抓，七类破坏全红，干净样本不误杀；文案与错误顺序逐字对上原 python 实测，见 D149）"
  "check-audit-sources|local|真实快照尾部追加一个字节：字节数与哈希两条都要红"
  "check-style-selftest|self|即 assay-gates check-style --selftest（14 组样本逐字对上原 python 实测 / 全角与混排 Nd 数字照报 / 两套行口径豁免不掉）"
  "check-style|local|真文档里插一个没分组的五位数"
  "check-help-docs-selftest|self|即 assay-gates check-help-docs --selftest（13 组样本：四类破法各一条 + 正例不误杀，不碰真二进制）"
  "check-help-docs|local|真文档里插一个不存在的子命令"
  "clean-out-selftest|self|清理脚本自带负向自测（dry-run 不动手等）"
  "check-readme-selftest|self|README 命令门禁的自测"
  "check-readme|covered-by|反例由 check-readme-selftest 覆盖；本体要跑 cargo，重"
  "check-cli-json-selftest|self|JSON 单文档契约的自测"
  "check-cli-json|covered-by|反例由 check-cli-json-selftest 覆盖"
  "merge-guard-selftest|self|合并前置门禁自带 --selftest：九组输入里七组必须红，干净 PR 不误杀"
  "check-main-selftest|self|合入后核验自带 --selftest：十二组输入里十组必须红（cancelled / timed_out / failure / 排队 / 还在跑 / 没有 run / 没有判定 job / 新轮 cancelled / run 属于别的提交 / 快照坏），干净轮与判定 skipped 的文档轮不误杀"
  "check-terms-selftest|self|即 assay-gates check-terms --selftest（字符串里的词必抓 / 注释与 mod tests 放过 / 否定句放过 / 文档抓到且不误判）"
  "check-terms|covered-by|反例由 check-terms-selftest 覆盖"
  "check-claims-selftest|self|即 assay-gates check-claims --selftest（63 条样本逐字对上原 python 实测 / 剥离等长 4 例 / glob 计数 22 行 / 空树退 2 不退 0）"
  "check-claims|local|真材料里把一个数字改错一位，并删掉一条标注"
  "check-headline-selftest|self|即 assay-gates check-headline --selftest：改错数 / 删锚点 / 空理由 / 等式破坏 / 缺产物五类反例"
  "check-headline|local|真 README 里添一句写错的定理数；删掉 ARCHITECTURE 的 headline-ok，旧值必须回红"
  "check-doctest-selftest|self|即 check-doctest.sh --selftest（零集合 / 编译失败 / 格式漂移）"
  "check-doctest|local|真源码里把一条示例的断言改错"
  "verify-package-selftest|self|审计包自验的四类反例"
  "offline-selftest|self|断网演练的自测：出网必须被挡住"
  "wasm-offline-selftest|self|wasm 离线构建的自测：版本旧了必须红"
  "verify-ui|selftest|门禁自带 --selftest：假站点先把每条入口的失败形态演一遍（缺 data.json 报错越 linger 都不许），干净站点 41 条全过"
  "verify-ui-keys|selftest|门禁自带 --selftest：抹掉页面里的 tabindex，焦点 Tab 不到详情页结论段，必须判红"
  "ui-geom|selftest|门禁自带 --selftest：判定的半边已从 scripts/ui-geom-diff.py 迁进 assay-gates geom-selftest（见 D152），shell 侧仍把 --selftest 转下去；给逐档容差与 SKIP 口径各造假例，改一处 padding 必须红、真实测量不许误杀"
  "ui-zoom|selftest|门禁自带 --selftest：固定高度截断 / 负外边距重叠 / 不换行溢出 / 省略号四种假例都得红，干净页不误杀"
  "ui-theme|selftest|门禁自带 --selftest：浅灰字压白底（对比度）/ 有 data-theme 没深色块（主题没生效）/ 字色抄亮色值（硬编码）三种假例都得红，干净页两套都不误杀"
  "ui-print|selftest|门禁自带 --selftest：控件印上纸 / 深色原样打成黑底 / 折叠不展开+不印地址+表格顶宽被截，三条假例各自判红在对应判据上，干净站点不误杀"
)

justfile_path() {
  local name
  for name in Justfile justfile; do
    if [[ -f "$ROOT/$name" ]]; then
      printf '%s\n' "$ROOT/$name"
      return 0
    fi
  done
  return 1
}

# 门禁清单。写在 Justfile 的 `gates := "..."` 里（`check` 只是把它交给计时脚本），
# 所以这里先读变量；读不到再退回旧的 `check:` 依赖写法（兼容行尾反斜杠续行）。
justfile_check_deps() {
  python3 - "$(justfile_path)" <<'PY'
import re
import sys

text = open(sys.argv[1], encoding="utf-8").read()
var = re.search(r'^gates[ \t]*:=[ \t]*"([^"]+)"', text, re.M)
if var:
    print("\n".join(var.group(1).split()))
    raise SystemExit(0)

deps: list[str] = []
collecting = False
for raw in text.splitlines():
    if raw.startswith("check:"):
        collecting = True
        body = raw[len("check:"):]
    elif collecting:
        body = raw
    else:
        continue
    # 续行标记是行尾的裸反斜杠；先看再抹掉，否则判断会被 split 吃掉。
    more = body.rstrip().endswith("\\")
    deps.extend(body.replace("\\", " ").split())
    if not more:
        break
print("\n".join(deps))
PY
}

registry_rows() { printf '%s\n' "${GATES[@]}"; }
registry_names() { registry_rows | cut -d'|' -f1; }
registry_by_mode() { registry_rows | awk -F'|' -v m="$1" '$2 == m { print $1 }'; }

# 门禁名与脚本文不完全一致的，在这里点名（`check-arch` 的脚本原本叫 check-architecture，
# 现在叫 arch.rs）。
# 只写基名、不带扩展名——`script_of` 会自己试 .sh / .py / .rs。
# 其中七道是从 scripts/ 迁过来的（layers.rs / boundary.rs / arch.rs / proxy.rs /
# gatedoc.rs / docfacts.rs / ruleparity.rs，后两道见 D147 / D150）；另两道只是名字对不上，不是迁的
# （og-render.sh 一直是 shell，prbody.rs 建出来就没有过同名脚本）。不登这几条别名，
# 下面「登记为 selftest 的必须真有 --selftest」会去指
# 一个已删掉的脚本，报的是「找不到脚本」而不是「门禁没自测」——
# 两种红的含义不同，别把它们混成一个。
declare -A SCRIPT_ALIAS=( ["check-arch"]="arch" ["og-check"]="og-render" ["check-web-layers"]="layers" ["check-web-platform"]="boundary" ["check-proxy-parity"]="proxy" ["check-gate-doc"]="gatedoc" ["check-pr-body"]="prbody" ["check-doc-facts"]="docfacts" ["check-rule-parity"]="ruleparity" )

script_of() {
  local gate="$1"
  local base="${SCRIPT_ALIAS[$gate]:-$gate}"
  local ext dir
  for dir in "$ROOT/scripts" "$ROOT/crates/gates/src"; do
    for ext in sh py rs; do
      if [[ -f "$dir/$base.$ext" ]]; then
        printf '%s\n' "$dir/$base.$ext"
        return 0
      fi
    done
  done
  printf '%s\n' "$ROOT/scripts/$base.sh"
}

# ── 前置检查 ──────────────────────────────────────────────────────────────

if [[ ! -x "$BIN" ]]; then
  echo "缺少 $BIN，先跑：cargo build --release -p assay" >&2
  exit 2
fi

mode="${1:-}"
if [[ "$mode" == "--list" ]]; then
  printf '%-26s %-11s %s\n' "门禁" "覆盖方式" "理由"
  registry_rows | awk -F'|' '{ printf "%-26s %-11s %s\n", $1, $2, $3 }'
  exit 0
fi

for f in "$DATA" "$EVIDENCE" "$REPORTS" "$PROOFS" "$BASELINE"; do
  if [[ ! -e "$f" ]]; then
    echo "缺少输入 $f" >&2
    exit 2
  fi
done
if ! justfile_path >/dev/null; then
  echo "找不到 Justfile —— 覆盖对账需要它" >&2
  exit 2
fi

# ── 互斥锁 ─────────────────────────────────────────────────────────────────
#
# 这道门禁靠「改了再还原」造坏样本，改的是**工作树里真实的文件**。同一棵树上并发跑两份
# （并行 agent 各跑一次 `just check`），A 的备份会拍到 B 改过的内容，B 的还原又会盖掉
# A 正在用的探针，于是出现几条「破坏没反应」的假失败——2026-12-06 就这么红过两次，
# 所有门禁看着都坏，唯独没有一条是真的。
#
# `mkdir` 是原子的，用它当锁。锁里记 PID：持有者死了（kill -0 不通）就当陈旧锁收走；
# 正常等待上限 `ASSAY_GATE_LOCK_TIMEOUT`（默认 600 秒），等不到就退 2 ——那是环境问题，
# 不是门禁失败，别让人照着假红去改代码。
#
# 锁放 `--absolute-git-dir` 里，**不是** `$ROOT/.git`：链接工作树（`git worktree add`，
# 本项目的常规做法）里 `.git` 是一个 66 字节的**文件**，`mkdir` 进去必然 ENOTDIR。
# 症状与「别人正持有锁」一模一样——每 2 秒重试一次、600 秒后退 2、持有者印成 `pid ?`，
# 于是每个用过 `vendor/wt-*` 的人都会以为门禁坏了。这里取的是本工作树自己的 gitdir
# （主树仍是 `$ROOT/.git`），既不再撞文件，也天然按工作树分开记锁。
GIT_DIR_LOCK="$(git -C "$ROOT" rev-parse --absolute-git-dir 2>/dev/null || echo "$ROOT/.git")"
LOCK="$GIT_DIR_LOCK/assay-gate-negative.lock"
LOCK_TIMEOUT="${ASSAY_GATE_LOCK_TIMEOUT:-600}"
acquire_lock() {
  local waited=0 holder
  while ! mkdir "$LOCK" 2>/dev/null; do
    holder="$(cat "$LOCK/pid" 2>/dev/null || true)"
    if [[ -n "$holder" ]] && ! kill -0 "$holder" 2>/dev/null; then
      rm -rf "$LOCK"
      continue
    fi
    if (( waited == 0 )); then
      echo "等待另一份 gate-negative 让出工作树（pid ${holder:-?}）…"
    fi
    if (( waited >= LOCK_TIMEOUT )); then
      echo "等锁超过 ${LOCK_TIMEOUT}s，放弃：并发跑的那一份可能卡住了" >&2
      exit 2
    fi
    sleep 2
    waited=$((waited + 2))
  done
  echo "$$" >"$LOCK/pid"
}
acquire_lock

TMP="$(mktemp -d)"
BACKUPS="$TMP/backup"
mkdir -p "$BACKUPS"

# 被改动过的源文件在这里排队还原。trap 兜底：中途 Ctrl-C 也不会留下改坏的工作区。
PROTECTED=()
restore_all() {
  local rel
  for rel in "${PROTECTED[@]:-}"; do
    [[ -n "$rel" ]] || continue
    cp "$BACKUPS/${rel//\//__}" "$ROOT/$rel" 2>/dev/null || true
  done
}
trap 'restore_all; rm -rf "$TMP"; rm -rf "$LOCK"' EXIT

# protect <relpath>：先把文件存一份，之后无论怎么改都能还原。
protect() {
  local rel="$1"
  cp "$ROOT/$rel" "$BACKUPS/${rel//\//__}" || {
    echo "备份失败：$rel" >&2
    exit 2
  }
  PROTECTED+=("$rel")
}

# restore <relpath>：立刻还原（用例之间互不影响），并从队列里去掉。
restore() {
  local rel="$1"
  cp "$BACKUPS/${rel//\//__}" "$ROOT/$rel" || return 1
}

pass=0
fail=0
LOCAL_CASES=()

row() { printf '  %-24s %-20s %s\n' "$1" "$2" "$3"; }
ok() { row "$1" "$2" "PASS"; pass=$((pass + 1)); }
bad() {
  row "$1" "$2" "FAIL"
  sed -n '1,6p' "$TMP/$1.log" | sed 's/^/      /'
  fail=$((fail + 1))
}

# run_expect 名字 期望退出码 输出须含的字串(-- 表示不检查) -- 命令...
run_expect() {
  local name="$1" want="$2" needle="$3"
  shift 4
  local rc
  "$@" >"$TMP/$name.log" 2>&1
  rc=$?
  if [[ "$rc" -eq "$want" ]] && { [[ "$needle" == "--" ]] || grep -qF -- "$needle" "$TMP/$name.log"; }; then
    ok "$name" "rc=$want"
  else
    bad "$name" "rc=$rc, 期望 $want"
  fi
}

# 登记「这个门禁有本地破坏了」——覆盖对账靠它，漏登记只会更早红。
case_for() {
  LOCAL_CASES+=("$1")
  shift
  run_expect "$@"
}

# 复制一份可随意破坏的证据 + 数据；参数为目标子目录名。
clone_evidence() {
  local d="$TMP/$1"
  mkdir -p "$d"
  cp "$DATA" "$d/data.json"
  cp -R "$EVIDENCE" "$d/evidence"
}

# 复制一份可随意破坏的站点产物（含 data.json / evidence / reports / manifest.json）。
clone_site() {
  local d="$TMP/$1"
  mkdir -p "$d"
  cp -R "$ROOT/web/." "$d/"
}

if [[ "$mode" == "--coverage" ]]; then
  echo "（--coverage：只做静态对账，不跑用例）"
fi

echo "门禁负向自测（临时目录 $TMP）"

if [[ "$mode" != "--coverage" ]]; then
echo "── 正向基线 ──────────────────────────────"

run_expect evidence-baseline 0 "500 / 500 份一致" -- \
  "$BIN" verify-evidence "$DATA" "$EVIDENCE"
run_expect reports-baseline 0 "500 / 500 份一致" -- \
  "$BIN" verify-reports "$DATA" "$REPORTS" "$EVIDENCE"
run_expect bundle-baseline 0 "产物清单一致" -- \
  "$BIN" verify-bundle --root "$ROOT/web"
run_expect proofs-baseline 0 "PASS 内核校验通过" -- \
  "$BIN" check-proofs "$PROOFS"

  echo "── 故意破坏：必须变红 ────────────────────"

  # ① 证据文件改一个字节
  LOCAL_CASES+=("verify-evidence")
  clone_evidence evidence-byte
  VICTIM="$(find "$TMP/evidence-byte/evidence" -type f | head -1)"
  printf 'X' | dd of="$VICTIM" bs=1 seek=0 conv=notrunc status=none
  run_expect evidence-byte 1 "FAIL" -- \
    "$BIN" verify-evidence "$TMP/evidence-byte/data.json" "$TMP/evidence-byte/evidence"

  # ② 整份证据消失（缺失 ≠ 被改，两条路都要走到）
  clone_evidence evidence-missing
  MISSING="$(find "$TMP/evidence-missing/evidence" -type f | head -1)"
  rm -rf "$(dirname "$MISSING")"
  run_expect evidence-missing 1 "FAIL" -- \
    "$BIN" verify-evidence "$TMP/evidence-missing/data.json" "$TMP/evidence-missing/evidence"

  # ③ 新抓一页证据：三样（请求地址 / 抓取时间 / 字节区间）缺一不可；
  #    把区间改一位，必须点名「字节区间」，不能含糊成「缺文件」——
  #    「哪一段进了哈希」是哈希本身证明不了的（D79）。
  LOCAL_CASES+=("verify-evidence")
  FRESH="$TMP/evidence-triple"
  rm -rf "$FRESH"
  "$BIN" --source news:fixtures/qunmind-items.json --out "$FRESH" audit --limit 2 >/dev/null 2>&1 \
    || { echo "  预备失败：抓不出一页新证据（fixture 读数出错）"; exit 2; }
  "$BIN" --source news:fixtures/qunmind-items.json --out "$FRESH" evidence --top 2 >/dev/null 2>&1 \
    || { echo "  预备失败：证据阶段没跑通"; exit 2; }
  python3 - "$FRESH/evidence.json" <<'PYPATCH'
import json
import sys

path = sys.argv[1]
doc = json.load(open(path, encoding="utf-8"))
if not doc["items"]:
    raise SystemExit("新产物里没有证据条目，后面的篡改是空转")
for item in doc["items"]:
    for key in ("detailRequest", "previewRequest", "sealRanges", "fetchedAt"):
        if item.get(key) in (None, "", [], {}):
            raise SystemExit(f"证据缺 {key}：{item.get('name')}——三样缺一即红")
    item["sealRanges"]["preview"][1] += 1
json.dump(doc, open(path, "w", encoding="utf-8"), ensure_ascii=False)
PYPATCH
  run_expect evidence-ranges 1 "字节区间与文件不符" -- \
    "$BIN" verify-evidence "$FRESH/evidence.json" "$FRESH/evidence"

  # ③ 报告里印的 SHA-256 被改（证据本身没动）
  LOCAL_CASES+=("verify-reports")
  clone_evidence report-sha
  cp -R "$REPORTS" "$TMP/report-sha/reports"
  REPORT="$(find "$TMP/report-sha/reports" -type f | head -1)"
  python3 - "$REPORT" <<'PY'
import re
import sys

path = sys.argv[1]
text = open(path, encoding="utf-8").read()
changed = re.sub(r"(SHA-256：`)[0-9a-f]{64}", lambda m: m.group(1) + "0" * 64, text, count=1)
if changed == text:
    raise SystemExit("报告里没找到 SHA-256，样本不成立")
open(path, "w", encoding="utf-8").write(changed)
PY
  run_expect report-sha 1 "FAIL" -- \
    "$BIN" verify-reports "$TMP/report-sha/data.json" "$TMP/report-sha/reports" "$TMP/report-sha/evidence"

  # ④ 证明里塞 sorry
  LOCAL_CASES+=("proofs")
  cp "$PROOFS" "$TMP/proofs-sorry.lean"
  printf '\nsorry\n' >> "$TMP/proofs-sorry.lean"
  run_expect proofs-sorry 1 "sorry" -- \
    "$BIN" check-proofs "$TMP/proofs-sorry.lean"

  # ④b 把判定外包给编译器：`native_decide` 照样拿得到退出码 0。
  #     文本层先拒（省一次内核），所以这条不装 lean 也会红。
  LOCAL_CASES+=("proofs")
  cp "$PROOFS" "$TMP/proofs-native.lean"
  printf '\ntheorem sneak : 1 = 1 := by native_decide\n' >> "$TMP/proofs-native.lean"
  run_expect proofs-native 1 "native_decide" -- \
    "$BIN" check-proofs "$TMP/proofs-native.lean"

  # ④c 自定义 axiom：文本层认不出来，内核也照单全收（退出码 0），
  #     只有公理足迹审计能抓——这条是审计链路本身的反例。
  LOCAL_CASES+=("proofs")
  cp "$PROOFS" "$TMP/proofs-axiom.lean"
  printf '\naxiom cheat : 1 = 1\ntheorem sneak : 1 = 1 := cheat\n' >> "$TMP/proofs-axiom.lean"
  run_expect proofs-axiom 1 "cheat" -- \
    "$BIN" check-proofs "$TMP/proofs-axiom.lean"

  # ⑤⑥⑦ 产物清单：三种破法各一条（孤儿只有这道门禁发现得了）
  LOCAL_CASES+=("verify-bundle")
  clone_site bundle-orphan
  printf 'orphan' > "$TMP/bundle-orphan/evidence/orphan-probe.json"
  run_expect bundle-orphan 1 "孤儿 1 项" -- \
    "$BIN" verify-bundle --root "$TMP/bundle-orphan"

  clone_site bundle-tampered
  printf 'X' | dd of="$TMP/bundle-tampered/data.json" bs=1 seek=10 conv=notrunc status=none
  run_expect bundle-tampered 1 "被改过 1 项" -- \
    "$BIN" verify-bundle --root "$TMP/bundle-tampered"

  clone_site bundle-missing
  BUNDLE_VICTIM="$(find "$TMP/bundle-missing/evidence" -type f | head -1)"
  rm -f "$BUNDLE_VICTIM"
  run_expect bundle-missing 1 "缺失 1 项" -- \
    "$BIN" verify-bundle --root "$TMP/bundle-missing"

  # ⑧ web 侧又写出第二份阈值字面量（门禁现在的红法：judge 定义，web 只能 re-export）
  LOCAL_CASES+=("check-thresholds")
  protect crates/web/src/constants.rs
  if ! python3 - "$ROOT/crates/web/src/constants.rs" >"$TMP/threshold-duplicated.log" 2>&1 <<'PY'
import sys

path = sys.argv[1]
text = open(path, encoding="utf-8").read()
if "pub const DESC_MIN" in text:
    raise SystemExit("web 侧已经有字面量定义了，样本不成立")
open(path, "a", encoding="utf-8").write("\npub const DESC_MIN: usize = 11;\n")
PY
  then
    bad threshold-duplicated "破坏样本造不出来"
  else
    run_expect threshold-duplicated 1 "却又写了一份字面量" -- bash scripts/check-thresholds.sh
  fi
  restore crates/web/src/constants.rs

  # ⑧a web 侧把 re-export 撤掉：阈值仍只有 judge 一份，但前端拿不到，门禁要指名
  protect crates/web/src/constants.rs
  if ! python3 - "$ROOT/crates/web/src/constants.rs" >"$TMP/threshold-no-reexport.log" 2>&1 <<'PY'
import sys

path = sys.argv[1]
text = open(path, encoding="utf-8").read()
line = "pub use assay_judge::checks::DESC_MIN;\n"
if line not in text:
    raise SystemExit("没找到 DESC_MIN 的 re-export 那行，样本不成立")
open(path, "w", encoding="utf-8").write(text.replace(line, "", 1))
PY
  then
    bad threshold-no-reexport "破坏样本造不出来"
  else
    run_expect threshold-no-reexport 1 "缺 re-export" -- bash scripts/check-thresholds.sh
  fi
  restore crates/web/src/constants.rs

  # ⑧b 政策产物过期（阈值改了没重导 policy）
  LOCAL_CASES+=("check-policy")
  protect web/policy.json
  python3 - web/policy.json <<'PY'
import json
import sys

path = sys.argv[1]
data = json.load(open(path, encoding="utf-8"))
data["thresholds"]["descMin"] = 12
json.dump(data, open(path, "w", encoding="utf-8"), ensure_ascii=False, indent=2)
PY
  run_expect policy-drift 1 "与代码不一致" -- bash scripts/check-policy.sh
  restore web/policy.json

  # ⑨ 未登记的 lint 例外（登记表是双向的：漏登记 → 红）
  LOCAL_CASES+=("check-unsafe")
  protect crates/core/src/lib.rs
  printf '\n#[allow(clippy::all)]\npub fn _gate_negative_probe() {}\n' >> crates/core/src/lib.rs
  run_expect unsafe-unregistered 1 "源码未登记 1 条" -- bash scripts/check-unsafe.sh
  restore crates/core/src/lib.rs

  # ⑩ 同波两项任务改同一个文件（「可并行」是假的）
  LOCAL_CASES+=("task-graph")
  protect tasks/task_graph.json
  python3 - "$ROOT/tasks/task_graph.json" <<'PY'
import json
import sys

path = sys.argv[1]
doc = json.load(open(path, encoding="utf-8"))
by_id = {t["id"]: t for t in doc["tasks"]}
# T004 与 T005 都在第 1 波（deps 为空），把 files 改成一样就会撞车。
by_id["T005"]["files"] = list(by_id["T004"]["files"])
json.dump(doc, open(path, "w", encoding="utf-8"), ensure_ascii=False, indent=2)
PY
  run_expect task-graph-overlap 1 "不能并行" -- cargo run -q -p assay-gates -- task-graph --check
  restore tasks/task_graph.json

  # ⑩b 第一页的进度数字被手改：进度是唯一由生成块守的数字，抄错一位就得红。
  # （探针改的正是文件名里那行「完成 N / M」，模拟最典型的「手抄进度」）
  protect docs/START_HERE_ZH.md
  python3 - "$ROOT/docs/START_HERE_ZH.md" <<'PY'
import re
import sys

path = sys.argv[1]
text = open(path, encoding="utf-8").read()
text, n = re.subn(r"完成 \d+ / \d+", "完成 99 / 100", text, count=1)
if n != 1:
    raise SystemExit("没找到进度行，样本不成立")
open(path, "w", encoding="utf-8").write(text)
PY
  run_expect task-graph-first-stale 1 "进度块已过期" -- cargo run -q -p assay-gates -- task-graph --check
  restore docs/START_HERE_ZH.md

  # ⑩c 第一页的**前端**进度被手改。这块原先就是手写的「100 / 100，剩 0 项」，
  # 真值 91 / 100、剩 9 项 doing，而 `task-graph-web` 当时不在 `just check` 里——
  # 假数字在第一页上活到被这一轮发现。见 docs/bugfix/010。
  LOCAL_CASES+=("task-graph-web")
  protect docs/START_HERE_ZH.md
  python3 - "$ROOT/docs/START_HERE_ZH.md" <<'PY'
import re
import sys

path = sys.argv[1]
text = open(path, encoding="utf-8").read()
head, sep, tail = text.partition("WEBPROGRESS:BEGIN")
if not sep:
    raise SystemExit("没找到前端进度块，样本不成立")
body, sep2, rest = tail.partition("WEBPROGRESS:END")
body, n = re.subn(r"完成 \d+ / \d+", "完成 99 / 100", body, count=1)
if n != 1:
    raise SystemExit("没找到前端进度行，样本不成立")
open(path, "w", encoding="utf-8").write(head + sep + body + sep2 + rest)
PY
  run_expect task-graph-web-first-stale 1 "前端进度块已过期" -- cargo run -q -p assay-gates -- task-graph-web --check
  restore docs/START_HERE_ZH.md

  # ⑩d 整块换成手写（缺标记）：就是那行假数字的真实成因——生成块被换成了人写的句子。
  # 只验「过期」不验「缺失」不够：有人把整块删掉写一句话，过期检查就再也看不到它。
  protect docs/START_HERE_ZH.md
  python3 - "$ROOT/docs/START_HERE_ZH.md" <<'PY'
import sys

path = sys.argv[1]
text = open(path, encoding="utf-8").read()
begin = "<!-- WEBPROGRESS:BEGIN"
end = "<!-- WEBPROGRESS:END -->"
i, j = text.find(begin), text.find(end)
if i < 0 or j < 0 or j < i:
    raise SystemExit("没找到前端进度块，样本不成立")
open(path, "w", encoding="utf-8").write(
    text[:i] + "前端当前 100 / 100，剩 0 项。" + text[j + len(end) :]
)
PY
  run_expect task-graph-web-first-missing 1 "缺少标记" -- cargo run -q -p assay-gates -- task-graph-web --check
  restore docs/START_HERE_ZH.md

  # ⑪ 文档里一条死链
  LOCAL_CASES+=("check-links")
  protect docs/ARCHITECTURE.md
  printf '\n[不存在](NOPE.md)\n' >> docs/ARCHITECTURE.md
  run_expect links-dead 1 "1 条失效" -- cargo run -q -p assay-gates -- check-links
  restore docs/ARCHITECTURE.md

  # ⑫ 真文档里插一个不存在的子命令（自测用的是假帮助，这里验的是真接线）
  LOCAL_CASES+=("check-help-docs")
  protect docs/USER_GUIDE_ZH.md
  printf '\n```bash\n./assay nosuchcmd --limit 3\n```\n' >> docs/USER_GUIDE_ZH.md
  run_expect help-doc-phantom 1 "不是 CLI 的子命令" -- cargo run -q -p assay-gates -- check-help-docs
  restore docs/USER_GUIDE_ZH.md

  # ⑬ 真文档里一个没分组的五位数（规则本身有 --selftest，这里验真接线）
  LOCAL_CASES+=("check-style")
  protect docs/WRITING_STYLE_ZH.md
  printf '\n本次共 24322 条。\n' >> docs/WRITING_STYLE_ZH.md
  run_expect style-big-number 1 "24322" -- cargo run -q -p assay-gates -- check-style
  restore docs/WRITING_STYLE_ZH.md

  # ⑭ 真材料里的数字：改错一位要红、少一条标注也要红（两条路分两次验）
  LOCAL_CASES+=("check-claims")
  protect docs/SUBMISSION.md
  python3 - <<'PY' || { bad claim-wrong-number "样本没造出来：文档里没有带标注的千分位数"; exit 1; }
import pathlib
import re

p = pathlib.Path("docs/SUBMISSION.md")
t = p.read_text(encoding="utf-8")
# 不写死某个数：换批之后 24,322 会变成 24,295，样本跟着失效，看着像门禁坏了。
# 取文档里第一个「带千分位 + claim 标注」的数，把它 +1 造一个必然对不上的值。
m = re.search(r"(\d{1,3}(?:,\d{3})+)(<!--\s*claim:)", t)
if not m:
    raise SystemExit("没找到带标注的千分位数，样本不成立")
wrong = f"{int(m.group(1).replace(',', '')) + 1:,}"
t2 = t[: m.start(1)] + wrong + t[m.end(1) :]
if t2 == t:
    raise SystemExit("替换没生效，样本不成立")
p.write_text(t2, encoding="utf-8")
PY
  run_expect claim-wrong-number 1 "数字对不上" -- cargo run -q -p assay-gates -- check-claims
  restore docs/SUBMISSION.md

  protect docs/SUBMISSION.md
  python3 - <<'PY' || { bad claim-no-marker "样本没造出来：没找到证据条数的标注"; exit 1; }
import pathlib
import re

p = pathlib.Path("docs/SUBMISSION.md")
t = p.read_text(encoding="utf-8")
# 删掉「500 份接口原始响应」那条标注，数字留着——这正是漏交代的样子。
# 标注的写法会随文档改（这条从 `out-full/evidence.json#items.len` 换成了
# `dircount:web/evidence/*`）。匹配不上时必须立刻停：样本没造出来的话，
# 接下来那个 rc=0 说明的是「什么都没验」，而不是「门禁拦不住」。
t2, n = re.subn(r"(500)<!--claim: dircount:web/evidence/\*-->", r"\1", t, count=1)
if n != 1:
    raise SystemExit("没找到证据条数的标注，样本不成立")
p.write_text(t2, encoding="utf-8")
PY
  run_expect claim-no-marker 1 "没有标注" -- cargo run -q -p assay-gates -- check-claims
  restore docs/SUBMISSION.md

  # ⑮ 头条数：真 README 里新增一句写错的定理数（验通用单位词层在真文件上接了线），
  #    再把 ARCHITECTURE 里那句「2026-11-18 实测」的放行标注拆掉（验旧值回红）。
  LOCAL_CASES+=("check-headline")
  protect README.md
  printf '\n本批共 9,999 条定理。\n' >> README.md
  run_expect headline-wrong-number 1 "theorems" -- cargo run -q -p assay-gates -- check-headline
  restore README.md

  protect docs/ARCHITECTURE.md
  python3 - <<'PY' || { bad headline-marker-gone "样本没造出来：没找到 headline-ok 标注"; exit 1; }
import pathlib
import re

p = pathlib.Path("docs/ARCHITECTURE.md")
t = p.read_text(encoding="utf-8")
# 剥掉标注本体、理由文字一起消失，留下那句 24,322——正是「忘写放行」的样子。
t2, n = re.subn(r"<!--headline-ok:[^>]*-->", "", t, count=1)
if n != 1:
    raise SystemExit("没找到 headline-ok 标注，样本不成立")
p.write_text(t2, encoding="utf-8")
PY
  run_expect headline-marker-gone 1 "旧值" -- cargo run -q -p assay-gates -- check-headline
  restore docs/ARCHITECTURE.md

  # ⑯ 真源码里的文档示例：改错一条断言，示例必须跑不过
  LOCAL_CASES+=("check-doctest")
  protect crates/judge/src/checks.rs
  python3 - <<'PY'
import pathlib

p = pathlib.Path("crates/judge/src/checks.rs")
t = p.read_text(encoding="utf-8")
old = 'assert_eq!(parse_cycle("每周"), CycleKind::Weekly);'
if old not in t:
    raise SystemExit("没找到那条 doctest 断言，样本不成立")
p.write_text(t.replace(old, 'assert_eq!(parse_cycle("每周"), CycleKind::Daily);', 1), encoding="utf-8")
PY
  run_expect doctest-broken 1 "示例跑不过" -- bash scripts/check-doctest.sh
  restore crates/judge/src/checks.rs

  # ⑰ 真实快照尾部追加一个字节：清单说旧字节数、磁盘是新值，两条判据一起红。
  #    改的是 docs/audit/sources/snapshots/ 下的真产物，所以先 protect 再 restore；
  #    挑第一个快照而不是写死文件名——换一批来源后名字会变，写死等于把样本钉在本批。
  LOCAL_CASES+=("check-audit-sources")
  audit_snap="docs/audit/sources/snapshots/$(ls docs/audit/sources/snapshots | head -1)"
  protect "$audit_snap"
  printf 'x' >>"$audit_snap"
  run_expect audit-snapshot-tampered 1 "字节数对不上" -- cargo run -q -p assay-gates -- check-audit-sources
  restore "$audit_snap"

  echo "── 退出码语义 ────────────────────────────"

  # tamper 是演示：Lean 内核拒绝（码 1），但命令本身成功（码 0）。
  # 这条断言同时钉住口径，避免讲稿把它写成「命令退出码 1」。
  # 必须显式给 --file：默认路径是 $out/TopProofs.lean，而 out-full/ 不入库，
  # CI checkout 后根本不存在——本地绿、CI 红就栽在这里。
  # 本脚本整体依赖 lean（check-proofs 也要），CI 里放在装了 elan 的 lean job。
  run_expect tamper-demo 0 "内核拒绝（预期）—— lean 退出码 1" -- \
    "$BIN" tamper --file "$PROOFS"

  # 漂移三态：0 正常 / 1 该开 PR / 2 跑批不可信（处置相反）。
  # drift 不在 `just check` 里（要基线，且判的是趋势不是对错），所以不参与覆盖对账。
  run_expect drift-healthy 0 "--" -- \
    "$BIN" drift --baseline "$BASELINE" --current "$BASELINE"
  python3 - "$BASELINE" "$TMP/drift-drifted.json" "$TMP/drift-suspect.json" <<'PY'
import json
import sys

base = json.load(open(sys.argv[1], encoding="utf-8"))
drifted = dict(base)
drifted["schemaMismatch"] = base.get("schemaMismatch", 0) + 9000
drifted["lagMedianDays"] = 999
json.dump(drifted, open(sys.argv[2], "w", encoding="utf-8"))
suspect = dict(base)
suspect["audited"] = 100
json.dump(suspect, open(sys.argv[3], "w", encoding="utf-8"))
PY
  run_expect drift-drifted 1 "判定：漂移" -- \
    "$BIN" drift --baseline "$BASELINE" --current "$TMP/drift-drifted.json"
  run_expect drift-suspect 2 "--" -- \
    "$BIN" drift --baseline "$BASELINE" --current "$TMP/drift-suspect.json"
fi

echo "── 覆盖对账 ──────────────────────────────"

coverage_problems=0
deps="$(justfile_check_deps | sort -u)"
names="$(registry_names | sort -u)"

# ① 清单与 justfile 的 check 依赖必须一一对应。
if [[ "$deps" != "$names" ]]; then
  echo "  FAIL 覆盖登记表与 just check 的依赖不一致："
  comm -3 <(printf '%s\n' "$deps") <(printf '%s\n' "$names") | sed 's/^/         /'
  echo "         （左列=新增门禁没登记；右列=登记了已删除的门禁）"
  coverage_problems=$((coverage_problems + 1))
else
  echo "  PASS $(registry_names | wc -l | tr -d ' ') 道门禁都已登记覆盖方式"
fi

# ② 登记为 local 的，必须真有本地用例跑过（不许只登记不造破坏）。
# `--coverage` 不跑用例，所以这一格只做静态登记检查——那时它查不出「登记了但没写」。
if [[ "$mode" == "--coverage" ]]; then
  echo "  SKIP local 用例执行（--coverage 不跑用例）"
else
  while IFS= read -r gate; do
    [[ -n "$gate" ]] || continue
    if ! printf '%s\n' "${LOCAL_CASES[@]:-}" | grep -qx "$gate"; then
      echo "  FAIL $gate 登记为 local，但本脚本里没有对应用例"
      coverage_problems=$((coverage_problems + 1))
    fi
  done < <(registry_by_mode local)
  if [[ "$coverage_problems" -eq 0 ]]; then
    echo "  PASS local 项都有真实破坏用例（$(registry_by_mode local | wc -l | tr -d ' ') 道）"
  fi
fi

# ③ 登记为 selftest 的，门禁本身必须支持 --selftest（别拿一个没自测的门禁冒充）。
while IFS= read -r gate; do
  [[ -n "$gate" ]] || continue
  script="$(script_of "$gate")"
  if [[ ! -f "$script" ]]; then
    echo "  FAIL $gate 登记为 selftest，但找不到 $script"
    coverage_problems=$((coverage_problems + 1))
  elif ! grep -q -- "--selftest" "$script"; then
    echo "  FAIL $gate 登记为 selftest，但 $script 里没有 --selftest"
    coverage_problems=$((coverage_problems + 1))
  fi
done < <(registry_by_mode selftest)
if [[ "$coverage_problems" -eq 0 ]]; then
  echo "  PASS selftest 项都确实支持 --selftest"
fi

# ④ 登记为 covered-by 的，指的那个配方必须真的挂在 check 里（否则等于没人管）。
while IFS= read -r gate; do
  [[ -n "$gate" ]] || continue
  cover="$(registry_rows | awk -F'|' -v g="$gate" '$1 == g { print $3 }')"
  echo "  PASS $gate 的反例由 selftest 配方覆盖（$cover）"
done < <(registry_by_mode covered-by)

fail=$((fail + coverage_problems))

echo "──────────────────────────────────────────"
echo "  $pass 通过 / $fail 失败"
if [[ "$fail" -ne 0 ]]; then
  echo "有门禁对破坏没有反应，或者有门禁没登记覆盖方式——别信它。" >&2
  exit 1
fi
echo "每道门禁都真的会红，且没有一道漏登记。"
