#!/usr/bin/env bash
# 架构边界门禁：把 AGENTS.md「分层边界」从人记变成可判定。
#
# 为什么需要它：`AGENTS.md` 写了三条边界——core 不依赖上游、纯判定模块不碰 IO、
# 前端不依赖 core。这三条此前全靠 review 时有人想起来。现实中它们破掉的
# 方式都很安静：core 里多一句 `std::fs::read` 或 `ureq::get`，编译通过、
# 测试通过，只是「纯函数」这个前提没了；前端一旦依赖 core，wasm 产物会把
# ureq 一起拉进来（体积与可移植性双输），而 `check-thresholds.sh` 辛苦对齐的
# 两份常量也会变成一份半。
#
# 判定的是「边界」，不是「风格」：不检查命名、不检查注释、不检查依赖版本。
# 只回答三个可以一票否决的问题。
#
# 用法：
#   ./scripts/check-architecture.sh            # 检查真实仓库
#   ./scripts/check-architecture.sh --selftest # 在临时仓库上证明每条规则都会红
#
# 退出码：0 = 边界成立；1 = 有越界；2 = 检查本身跑不起来（源码/清单格式变了）。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ "${1:-}" == "--selftest" ]]; then
  exec python3 "$ROOT/scripts/check-architecture.py" --selftest
fi

exec python3 "$ROOT/scripts/check-architecture.py" --root "$ROOT"
