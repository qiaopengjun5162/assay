#!/usr/bin/env bash
# 等 PR 的 checks 与 mergeable 都落定，再走 merge-guard 合入。
# 判据三件：没有任何 check 的 conclusion 为空（覆盖 QUEUED/IN_PROGRESS/未登记）、
#           mergeable 已算出（非 UNKNOWN）、至少有一条 check。
# 只看 status 字段会漏：mutants 分片在跑时 status 可能是空的而 conclusion 为 null。
# 用法: merge-when-green.sh <PR>
set -u
pr="${1:?用法: merge-when-green.sh <PR>}"
cd /Users/qiaopengjun/Code/Rust/assay || exit 2
for i in $(seq 1 90); do
  json=$(gh pr view "$pr" --json mergeable,statusCheckRollup 2>/dev/null) || { sleep 15; continue; }
  read -r open total mergeable <<<"$(printf '%s' "$json" | python3 -c '
import json,sys
d=json.load(sys.stdin); r=d.get("statusCheckRollup") or []
print(sum(1 for c in r if not c.get("conclusion")), len(r), d.get("mergeable") or "UNKNOWN")' 2>/dev/null)"
  echo "第 ${i} 次：未落定=${open:-?} 总数=${total:-?} mergeable=${mergeable:-?}"
  if [ "${open:-1}" = "0" ] && [ "${total:-0}" -gt 0 ] && [ "$mergeable" != "UNKNOWN" ]; then break; fi
  sleep 20
done
echo "== 落定，走 guard =="
./scripts/merge-guard.sh --pr "$pr" || { echo "GUARD_BLOCKED"; exit 1; }
gh pr merge "$pr" --squash --delete-branch && echo "MERGED_$pr"
