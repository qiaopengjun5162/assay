#!/usr/bin/env bash
# 上台前的整场演练：九视图 + 三个必演动作（搜词 → 进详情 → 看证据链/重算）按台上顺序走一遍，
# 每一步都写清「该说什么」，并断言页面**真的到位**（区域标题在、该段在、该动作真生效），
# 任一步失败立即停并说出第几步。
#
# 为什么需要它：其余门禁都是分项证据——`verify-ui` 证明入口点得通，`ui-geom` 证明盒模型没变，
# `a11y` 证明读屏念得出。分项全绿也证明不了「一整场按顺序演下来还成立」：第一步搜出来的词到
# 第二幕没了、详情页少了证据段、证明页换成了别的数据——每一项单跑都能过，串起来才露馅。
# 所以这里刻意**串行**、刻意**第一步失败就停**，并且失败时只说「第几步」，不含糊其辞。
#
# 姿态与既有门禁一致：本机 Chrome、无头、`--dump-dom` 收结果、不起新依赖。
# 与 `verify-ui.sh` 的分工是「同一批视图、不同的判据」：那个查 41 条真实入口的细节，
# 这个只回答「台上这十步能不能一口气走完，走完观众看到的是不是我们要说的那件事」。
#
# 用法：
#   bash scripts/demo-onstage.sh                 # 默认演练：不起浏览器，只列步骤与判据（退 0）
#   bash scripts/demo-onstage.sh --dry-run       # 同上，显式写出来
#   bash scripts/demo-onstage.sh --run           # 真跑：逐视图打开、逐步断言、日志落 target/demo/
#   bash scripts/demo-onstage.sh --run --keep    # 连被服务的那份 dist 快照也留着复盘
#   bash scripts/demo-onstage.sh 我的.json       # 另一个演示：观众自带 JSON 的当场体检（CLI）
#   bash scripts/demo-onstage.sh --json [x.json] # 同上，显式写出来（缺省用 fixtures/daily-news.json）
#
# 退出码：0 = 演练完整走完（或 dry-run 列完）；1 = 第 N 步失败，日志里写着是哪一步；
#         2 = 环境不齐（dist / 数据没就绪、找不到 Chrome），先 `just web` 再来。
#
# 日志只写 target 下（`target/demo/<时间戳>/`），不碰 web/ 这类冻结产物。
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
DIST="$ROOT/crates/web/dist"
CHROME="${CHROME:-}"

MODE=dry
KEEP=0
JSON_SRC=""
JSON_OUT=""

usage() { sed -n '/^# 用法：/,/^# 日志只写/p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --dry-run) MODE=dry ;;
    --run) MODE=run ;;
    --keep) KEEP=1 ;;
    --) ;;
    --json)
      MODE=json
      if [[ -n "${2:-}" && "${2:-}" != --* ]]; then JSON_SRC="$2"; shift; fi
      ;;
    -*) echo "未识别的参数：$1（可用 --dry-run / --run / --keep / --json）" >&2; exit 2 ;;
    *) MODE=json; JSON_SRC="$1" ;;
  esac
  shift
done

# ── 另一个人人看得懂的小演示：观众随手给一份 JSON，当场出人话清单 ────────────────
# 原样保留（docs/USER_GUIDE_ZH.md 与 docs/PITCH.md 都按这个用法写的）：数据源或链路坏了才非 0。
run_json_demo() {
  local SRC="${1:-$ROOT/fixtures/daily-news.json}"
  if [[ ! -f "$SRC" ]]; then
    echo "找不到数据文件：$SRC" >&2
    echo "用法：bash scripts/demo-onstage.sh 你的 JSON 路径" >&2
    return 1
  fi

  # 前置字段体检：适配器认 title / publishedAt，不是 name / updatedAt。
  # 现场用观众数据最容易在这里翻车——名字空白、超期全 0，还以为是工具坏了。
  python3 - "$SRC" <<'PY' || return 1
import json, sys
p = sys.argv[1]
try:
    d = json.load(open(p, encoding="utf-8"))
except Exception as e:
    print(f"JSON 解析失败：{e}", file=sys.stderr); raise SystemExit(1)
for key in ("platform", "declaredColumns", "items"):
    if key not in d:
        print(f"缺顶层字段 {key}（格式见 fixtures/daily-news.json）", file=sys.stderr)
        raise SystemExit(1)
items = d["items"] or []
if not items:
    print("items 是空的，没有可体检的条目", file=sys.stderr); raise SystemExit(1)
if any(not str(x.get("id", "")).strip() for x in items):
    print("有条目缺 id；id 必须唯一且非空", file=sys.stderr); raise SystemExit(1)
bad = [k for k in ("title", "publishedAt") if any(k in x for x in items)]
if not bad and any(("name" in x or "updatedAt" in x) for x in items):
    print("提示：条目用了 name / updatedAt，适配器认的是 title / publishedAt；", file=sys.stderr)
    print("      超期与条目名会算不出来（不是工具坏了）。", file=sys.stderr)
PY

  cargo build --release -q -p assay || return 1
  local BIN="$ROOT/target/release/assay"
  # 不能被函数收走：EXIT 陷阱在函数返回**之后**才跑，`local` 那时已经出作用域，
  # `set -u` 下读它就是一串「未绑定的变量」。
  JSON_OUT="$(mktemp -d)"
  trap 'rm -rf "$JSON_OUT"' EXIT

  echo "══ 当场体检 ══════════════════════════════════════════"
  echo "数据源：$SRC"
  echo "────────────────────────────────────────────────────────"
  echo "① 用同一套内核体检（audit）"
  "$BIN" --out "$JSON_OUT" --source "$SRC" audit --threads 2 | tail -2
  echo "② 聚合命中数（report）"
  "$BIN" --out "$JSON_OUT" report | tail -4
  echo "③ 把命中翻成人话（观众看的这一屏）"
  python3 - "$JSON_OUT/items.jsonl" "$JSON_OUT/summary.json" <<'PY'
import json, sys

items_path, summary_path = sys.argv[1], sys.argv[2]
rows = [json.loads(l) for l in open(items_path, encoding="utf-8") if l.strip()]
s = json.load(open(summary_path, encoding="utf-8"))

# 数字全部取 summary 的权威字段，这里不重算任何口径——
# 自己现算容易和 checks.rs 的判定分叉（历史上 schemaMismatch 就出过两个数）。
bad_fields = [r for r in rows if r.get("missingFields")]

print()
print(f"  这次查了 {s.get('audited', len(rows))} 条数据，结果：")
print(f"  • 声明有、实际给的字段对不上：{s.get('schemaMismatch', '?')} 条")
for r in bad_fields[:3]:
    miss = "、".join(r["missingFields"][:4])
    print(f"      「{r.get('name', '(无名)')[:24]}」缺：{miss}")
print(f"  • 超过 90 天没更新：{s.get('lagOver90Days', '?')} 条")
print(f"  • 字段说明不足：{s.get('noDescription', '?')} 条")
print(f"  • 整列全空：{s.get('allEmptyColumnDatasets', '?')} 条")
print()
print("  这些数字不是我说的——是 10 条公开规则算出来的，改阈值就是改结论。")
PY

  echo "════════════════════════════════════════════════════════"
  echo "  同一套尺子，换你的数据也一样查。用你自己的 JSON 重跑："
  echo "  bash scripts/demo-onstage.sh /path/to/your.json"
}

if [[ "$MODE" == json ]]; then
  run_json_demo "$JSON_SRC"
  exit $?
fi

# ── 演练的步骤表 ────────────────────────────────────────────────────────────
# 字段：序号|视图|地址|就绪选择器|区域标题|动作|该说什么
#
# 「区域标题」是这一步**到位**的判据，不是装饰：每页的 `<h1>` 由路由与数据决定，停在上一页时
# 它不会等于期望值。数据驱动的两页（详情 / 证明）写 `@name`——期望值取第 3 步点出来的那一条
# 的名字，顺带证明第 5 步说的还是同一份数据。
#
# 「动作」只有四种：none / search:<词> / open-row / recompute。刻意不引第三方驱动：这脚本
# 要能在别人机器上、临上台前十分钟跑起来，多一个依赖就多一次装东西。
STEPS=(
  '1|目录首屏|#/|.board .row|面向 AI 的高质量数据集测评工具|none|这是一屏目录：500 条公开数据集，一行一条。三列读数是样本量、空值率、停更天数。'
  '2|搜索|#/|.board .row|面向 AI 的高质量数据集测评工具|search:统计局|搜一个词。命中立刻收窄、命中处标底纹，关键词进地址栏——同事拿这条地址打开是同一份名单。'
  '3|详情||#d-verdict|@name|open-row|点结果第一行进详情。先给结论，不先给数字：往下是六维、声明对照、证据包、证明、原始响应。'
  '4|证据链/重算||#d-evidence|@name|recompute|证据段给的是两份原始字节和它们的 SHA-256。点重算：哈希在你自己这台机器的 CPU 上重算，对不上就是这份证据被动过。'
  '5|证明|#/proof/{id}|.pass-card|@name|none|这份数据的结论有一条 Lean 定理证着，定理名是固定链接，点得回原文。'
  '6|部门索引|#/depts|.deptcard|全部部门|none|按部门切：哪个部门的问题最集中，一屏看完。'
  '7|单个部门|#/dept/金华市生态环境局|.board .row|金华市生态环境局|none|进一个部门。尺子不换，只是范围缩小。'
  '8|证明索引|#/proofs|.board .row|机器证明索引|none|498 个能证的命题都在这里。证明是证据的子集——缺的那部分是平台只给表头、没有可证的命题。'
  '9|判定规则|#/checks|.checktable tbody tr|判定规则：每条结论的出处|none|十条规则和权重全摊开写在这。改阈值就是改结论，不是改观感。'
  '10|批次对比|#/compare|#cmp-a option|两批并排对比|none|换批次看漂移。同一批重跑结论逐字相同，不同批次才谈得上对比。'
)

STAMP="$(date +%Y%m%d-%H%M%S)"
LOG="$ROOT/target/demo/$STAMP"

plan() {
  for rec in "${STEPS[@]}"; do
    IFS='|' read -r idx view hash ready title action say <<<"$rec"
    printf '\n 第 %s 步 · %s%s\n' "$idx" "$view" \
      "$([[ $idx -le 4 ]] && echo '（台上必演）' || echo '')"
    printf '   说：%s\n' "$say"
    printf '   地址：%s\n' "${hash:-（不动，停在上一步的页面）}"
    printf '   到位判据：<h1> = %s，且 `%s` 在页面上\n' \
      "$([[ $title == @name ]] && echo '这一条数据集的名字' || echo "「$title」")" "$ready"
    [[ "$action" == search:* ]] && printf '   动作：在 input.search 里输入「%s」\n' "${action#search:}"
    [[ "$action" == open-row ]] && printf '   动作：点第一行的 a.rowlink\n'
    [[ "$action" == recompute ]] && printf '   动作：点 #d-evidence 里的重算按钮，等「哈希一致」徽标与 64 位哈希\n'
  done
}

# 跑前就绪检查。dry-run 只报告（列计划时有个数），真跑时是硬门：缺一项就别上台。
readiness() {
  local bad=0
  chk() {
    if eval "$2"; then printf '  ✓ %s\n' "$1"; else printf '  ✗ %s —— %s\n' "$1" "$3"; bad=1; fi
  }
  chk 'dist/index.html 在' "[[ -f '$DIST/index.html' ]]" '先 just web'
  chk 'dist 里有数据（data.json 非空）' "[[ -s '$DIST/data.json' ]]" '先 just web（数据随导出产物一起进 dist）'
  chk 'dist/evidence 有证据文件' "[[ -d '$DIST/evidence' ]] && [[ -n \"\$(ls -A '$DIST/evidence' 2>/dev/null)\" ]]" '证据空了，重算那一步必然假红'
  chk '构建完整（wasm 与 js 都在）' "[[ -n \"\$(ls '$DIST'/*.wasm 2>/dev/null)\" && -n \"\$(ls '$DIST'/*.js 2>/dev/null)\" ]]" '构建被打断过，重新 just web'
  return "$bad"
}

echo "══ 交付演练 · $(date '+%Y-%m-%d %H:%M:%S') ══════════════════════════════════"
echo "视图：目录 / 详情 / 证据链 / 证明 / 部门索引 / 单个部门 / 证明索引 / 判定规则 / 批次对比"
echo "必演动作（台上按这个顺序，不许跳）：① 搜关键词 → ② 进详情 → ③ 看证据链并重算"

echo
echo "── 跑前检查 ────────────────────────────────────────────"
if ! readiness; then
  if [[ "$MODE" == run ]]; then
    echo
    echo "环境没就绪。不补齐就演，红在半路比现在难看。" >&2
    exit 2
  fi
  echo "（dry-run 不拦；真跑会退 2）"
fi

echo
echo "── 步骤与判据 ──────────────────────────────────────────"
plan

if [[ "$MODE" == dry ]]; then
  echo
  echo "── 还差这几样才算演练 ──────────────────────────────────"
  echo "  · 真跑一遍：bash scripts/demo-onstage.sh --run（日志落 target/demo/）"
  echo "  · 失败按步号定位，改完从那一处重跑，别整场重头演"
  echo "  · 演完把脚本末尾列的标签提前开好，台上不要现搜"
  echo
  echo "dry-run 完成：${#STEPS[@]} 步的计划已列出，未起浏览器。"
  exit 0
fi

# ── 真跑 ────────────────────────────────────────────────────────────────────

# 找浏览器：与 a11y.sh / verify-ui.sh 同一套顺序，三处规则不分叉。
if [[ -z "$CHROME" ]]; then
  for c in \
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
    "$(command -v google-chrome || true)" \
    "$(command -v chromium || true)" \
    "$(command -v chromium-browser || true)"; do
    [[ -n "$c" && -x "$c" ]] && CHROME="$c" && break
  done
fi
[[ -n "$CHROME" ]] || { echo "没找到 Chrome/Chromium，用 CHROME=... 指定" >&2; exit 2; }

mkdir -p "$LOG"

# 步骤表落盘：日志本身就是「这一场演了什么」的凭据，探针也从它生成。
printf '%s\n' "${STEPS[@]}" >"$LOG/steps.psv"

# 探针页：一个与站点同源的壳，用 iframe 驱动真页面（File / Event 这些跨 realm 的对象
# 只在同源下成立，verify-ui.sh 撞过）。步骤表由 python 渲成 JSON，避免在 bash 里拼 JS 字符串。
python3 - "$LOG/steps.psv" "$LOG/probe.html" <<'PY'
import json, sys

src, out = sys.argv[1], sys.argv[2]
steps = []
for line in open(src, encoding="utf-8"):
    line = line.rstrip("\n")
    if not line:
        continue
    n, view, hash_, ready, title, action, say = line.split("|")
    steps.append({"n": int(n), "view": view, "hash": hash_, "ready": ready,
                  "title": title, "action": action, "say": say})

probe = r"""<!doctype html><meta charset="utf-8"><title>交付演练</title>
<body style="margin:0">
<iframe id="f" style="width:1300px;height:1100px;border:0"></iframe>
<pre id="o" style="font:12px/1.5 monospace;white-space:pre-wrap">WAIT</pre>
<script>
const STEPS = __STEPS__;
const f = document.getElementById('f'), out = [];
const sleep = ms => new Promise(r => setTimeout(r, ms));
let ctx = { id: '', name: '' }, stopped = false;
const say = line => out.push(line);
// 等不到时补一个真实请求：无头 Chrome 的虚拟时钟在没有真实 IO 在飞时会快进，
// 光 sleep 在虚拟时间里瞬间跑完，真实回调还没轮到（verify-ui.sh 同一处踩过）。
async function until(fn, tries = 130) {
  for (let i = 0; i < tries; i++) {
    if (fn()) return true;
    await fetch('./index.html', { cache: 'no-store' }).catch(() => {});
    await sleep(120);
  }
  return fn();
}
const h1 = doc => ((doc.querySelector('main h1') || {}).textContent || '').replace(/\s+/g, ' ').trim();

async function step(s, w, doc) {
  const hash = s.hash.replace('{id}', ctx.id ? encodeURIComponent(ctx.id) : '');
  if (hash) { w.location.hash = hash; await sleep(400); }

  // 动作在前、就绪判据在后：带动作的那两步，`ready` 记的是**落点**选择器（点进详情才有
  // `#d-verdict`），先查它等于查了个还没发生的东西。动作自己盯源头的元素，等不到就报错。
  if (s.action.startsWith('search:')) {
    if (!await until(() => !!doc.querySelector('input.search'), 60)) return '没有搜索框 input.search';
    const box = doc.querySelector('input.search');
    box.value = s.action.slice(7);
    box.dispatchEvent(new Event('input', { bubbles: true }));
    await until(() => w.location.hash.includes('q='));
    if (!doc.querySelectorAll('.board .row').length) return '搜「' + box.value + '」一条都没命中（演示词选废了）';
    if (!w.location.hash.includes('q=')) return '搜索词没进地址栏，观众拿不到同一份名单';
    if (!doc.querySelector('.row mark')) return '命中了却一处都没标底纹，观众看不出为什么是这几行';
  }

  if (s.action === 'open-row') {
    if (!await until(() => !!doc.querySelector('.board .row a.rowlink'), 60)) return '第一行没有 a.rowlink';
    const a = doc.querySelector('.board .row a.rowlink');
    a.click();
    if (!await until(() => !!doc.querySelector('#d-verdict')))
      return '点了行却没进详情（没有 #d-verdict）';
    await sleep(300);
    // 名字取**这一页自己的 `<h1>`**，不取行链接的文字：行链接里除了名字还捎着部门、
    // 「停更」这类标记，拿它当期望值会跟证明页的标题对不上（两页的 h1 都只是名字）。
    // 末尾的 `#` 是「复制这一段链接」的锚点图标，去掉再比。
    ctx.name = h1(doc).replace(/#+\s*$/, '').trim();
    if (!ctx.name) return '详情页没有数据集名（<h1> 是空的）';
    const m = decodeURIComponent(w.location.hash).match(/#\/detail\/(.+)$/);
    if (!m) return '进了详情但地址里没有 detail/，分享不出去';
    ctx.id = m[1];
  }

  if (s.action === 'recompute') {
    if (!await until(() => !!doc.querySelector('#d-evidence'), 60)) return '详情页没有证据段 #d-evidence';
    if (!doc.querySelector('#d-evidence .ev-timeline')) return '证据段没有抓取时间线 .ev-timeline';
    const seg = doc.querySelector('#d-evidence');
    seg.scrollIntoView();
    const btn = [...doc.querySelectorAll('#d-evidence .verify button.btn')]
      .find(b => (b.textContent || '').includes('重算'));
    if (!btn) return '证据段没有重算按钮';
    btn.click();
    if (!await until(() => !!doc.querySelector('#d-evidence .verify .chip.ok'), 170)) {
      const fail = ((doc.querySelector('#d-evidence .verify-fail') || {}).textContent || '没有失败面板')
        .replace(/\s+/g, ' ').slice(0, 120);
      return '重算没给出「哈希一致」（' + fail + '）';
    }
    const hex = ((doc.querySelector('#d-evidence .verify .mono-sm') || {}).textContent || '').trim();
    if (!/^[0-9a-f]{64}$/.test(hex)) return '重算结果没印出 64 位哈希：' + (hex || '(空)');
  }

  if (!await until(() => doc.querySelector(s.ready)))
    return '就绪元素 ' + s.ready + ' 没出现（页面没渲染出来：停在上一步或白屏）';
  await sleep(250);

  // 区域标题：证明这一步落在对的页上、而且说的还是那一件事。
  const want = s.title === '@name' ? ctx.name : s.title;
  const got = h1(doc).replace(/#+\s*$/, '').trim();
  if (!got) return '页面上没有 <h1>（区域标题缺失，落点不是这一页）';
  if (!got.includes(want)) return '区域标题是「' + got + '」，期望「' + want + '」';
  return '';
}

f.onload = async () => {
  const w = f.contentWindow, doc = f.contentDocument;
  try {
    for (const s of STEPS) {
      // 失败就 break：台上第一步塌了，后面九步的结论都是噪音，继续跑只会把「哪儿坏了」稀释掉。
      const err = await step(s, w, doc);
      if (err) { say('STEP ' + s.n + ' FAIL ' + err); stopped = true; break; }
      say('STEP ' + s.n + ' OK ' + s.ready + ' | h1=' + h1(doc).slice(0, 40) +
          ' | id=' + (ctx.id ? ctx.id.slice(0, 14) + '…' : '-'));
    }
  } catch (e) {
    say('STEP 0 FAIL 探针异常：' + e);
    stopped = true;
  }
  say('RESULT=' + (stopped ? 'FAIL' : 'PASS'));
  say('ID=' + ctx.id);
  say('NAME=' + ctx.name);
  say('===== DONE');
  document.getElementById('o').textContent = out.join('\n');
};
f.src = '/#/';
</script>
"""
open(out, "w", encoding="utf-8").write(probe.replace("__STEPS__", json.dumps(steps, ensure_ascii=False)))
PY
[[ -s "$LOG/probe.html" ]] || { echo "生成探针页失败" >&2; exit 2; }

# 服务的是 dist 的**快照**，不是 dist 本身：同一棵树上另有人 `just web` 时 trunk 会整份清空
# dist，探针文件跟着消失、页面拿到 404、一步都走不了（verify-ui.sh 的同一课）。快照之后
# 这一轮与别人什么时候重新构建无关，失败时还能在日志目录里原地复盘。
SERVE="$LOG/serve"
cp -R "$DIST" "$SERVE" || { echo "快照 dist 失败" >&2; exit 2; }
cp "$LOG/probe.html" "$SERVE/_demo-probe.html"

PORT="$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1]);s.close()')"
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$SERVE" >"$LOG/server.log" 2>&1 &
SRV_PID=$!
cleanup() {
  kill "$SRV_PID" 2>/dev/null
  wait "$SRV_PID" 2>/dev/null
  rm -f "$SERVE/_demo-probe.html"
  # 浏览器 profile 一回一个（十几 MB），日志里已经有它的结论，跑完就删。
  [[ "$KEEP" -eq 0 ]] && rm -rf "$LOG/chrome"
  # 过了也删被服务的快照（几十 MB）；没过就留着，原地复盘。
  [[ "$KEEP" -eq 0 && "${FAILED:-0}" -eq 0 ]] && rm -rf "$SERVE"
  return 0
}
trap cleanup EXIT
for _ in $(seq 40); do
  curl -s --max-time 2 -o /dev/null "http://127.0.0.1:$PORT/_demo-probe.html" && break
  sleep 0.25
done

START=$(python3 -c 'import time;print(time.time())')
# 与 verify-ui.sh 同款姿态：`--force-prefers-reduced-motion` 绕开无头 Chrome 里
# `startViewTransition` 的快照 promise 不 resolve、路由更新永远不落地（真实浏览器是好的）；
# `--user-data-dir` 一跑一个，避免几路共用 profile 时 iframe 的 load 永不触发。
DOM="$("$CHROME" --headless=new --no-sandbox --disable-gpu --force-prefers-reduced-motion \
  --user-data-dir="$LOG/chrome" \
  --virtual-time-budget=300000 --window-size=1400,1200 \
  --dump-dom "http://127.0.0.1:$PORT/_demo-probe.html" 2>/dev/null \
  | sed -n '/<pre/,/<\/pre>/p' | sed 's/<[^>]*>//g')"
# 秒级 `date` 在这台机器上量不出整场（本地全跑完常常不到 1 秒），用浮点秒并留一位小数。
ELAPSED=$(python3 -c "import sys;print(f'{float(sys.argv[1]) - float(sys.argv[2]):.1f}')" "$(python3 -c 'import time;print(time.time())')" "$START")
printf '%s\n' "$DOM" >"$LOG/probe.out"

FAIL_N=0
FAIL_WHY=""
DEMO_ID=""
DEMO_NAME=""
{
  printf '== W100 交付演练 %s ==\n' "$STAMP"
  printf '视图：目录 / 详情 / 证据链 / 证明 / 部门索引 / 单个部门 / 证明索引 / 判定规则 / 批次对比\n'
  printf '必演动作：① 搜关键词 → ② 进详情 → ③ 看证据链并重算\n\n'
  while IFS= read -r line; do
    [[ -z "$line" ]] && continue
    case "$line" in
      'STEP '*)
        rest="${line#STEP }"
        n="${rest%% *}"
        rest="${rest#* }"; verdict="${rest%% *}"
        detail="${rest#* }"
        IFS='|' read -r _ view _ _ _ _ say <<<"${STEPS[$((n - 1))]}"
        printf '第 %s 步 · %s → %s\n  说：%s\n  判据：%s\n' "$n" "$view" "$verdict" "$say" "$detail"
        if [[ "$verdict" == FAIL && "$FAIL_N" -eq 0 ]]; then FAIL_N="$n"; FAIL_WHY="$detail"; fi
        ;;
      RESULT=*) printf '\n%s\n' "$line" ;;
      ID=*) DEMO_ID="${line#ID=}"; printf '%s\n' "$line" ;;
      NAME=*) DEMO_NAME="${line#NAME=}"; printf '%s\n' "$line" ;;
      *) printf '%s\n' "$line" ;;
    esac
  done <<<"$DOM"
  printf '总时长：%ss（%s 步）\n' "$ELAPSED" "${#STEPS[@]}"
} >"$LOG/run.log"

echo
if [[ "$FAIL_N" -ne 0 ]]; then
  FAILED=1
  IFS='|' read -r _ view hash ready _ _ say <<<"${STEPS[$((FAIL_N - 1))]}"
  echo "✗ 第 $FAIL_N 步「$view」失败：$FAIL_WHY" >&2
  echo "  这一步该说：$say" >&2
  echo "  要到的位置：${hash:-（停在上一步的页面）}，判据 \`$ready\`" >&2
  echo "  日志：${LOG#"$ROOT/"}/run.log（快照留在 ${LOG#"$ROOT/"}/serve）" >&2
  echo "  修法：真浏览器打开那个地址看一遍再改；第 $FAIL_N 步之后的九步现在都用不上。" >&2
  exit 1
fi
if ! grep -q '^RESULT=PASS$' "$LOG/run.log"; then
  FAILED=1
  echo "✗ 探针没跑完（没有 RESULT=PASS）：看 ${LOG#"$ROOT/"}/probe.out 与 server.log" >&2
  exit 1
fi

echo "✓ ${#STEPS[@]} 步全部到位（区域标题逐条核对过），总时长 ${ELAPSED}s"
echo "  日志：${LOG#"$ROOT/"}/run.log"

# 上台前的标签单。台上现搜现点最容易慢半拍，这几个地址按顺序开好。
cat <<EOF

── 该提前打开的几个标签（\`just serve\` 起在 8080 之后）───────────────
  1  http://127.0.0.1:8080/#/                              目录首屏
  2  http://127.0.0.1:8080/#/detail/$DEMO_ID?s=d-evidence   第三幕落点：证据段已经在屏上
  3  http://127.0.0.1:8080/#/proof/$DEMO_ID                定理（就是这一条）
  4  http://127.0.0.1:8080/#/depts                          部门索引
  5  http://127.0.0.1:8080/#/checks                         规则十条

  开完切回第 1 个。搜词仍在台上现场输入（观众要看见它收窄），地址里的 q= 只留作
  「同一份名单」的凭据。「${DEMO_NAME:-这一条}」是这次演练选中的样本，换样本时同步改判据。
EOF
