#!/usr/bin/env bash
# 门禁脚本的前置：Python 版本。
#
# 为什么需要：`scripts/*` 里用了 3.10 的 `X | None` / `list[int]`。macOS 自带
# `/usr/bin/python3` 是 3.9.6，撞上去先抛的是语法层的
# `TypeError: unsupported operand type(s) for |`，看着像门禁坏了而不是环境不对——
# 2026-12-08 就这样误判过一次（CI 的跑者 python 版本也不固定，没有一处钉住）。
#
# 版本不够按 2 退出（「环境不满足」），不混进 1（「门禁红」）：两者的处置不同。
# macOS 上 `brew install python` 或直接用 `just`（它继承了 PATH）即可。
if ! command -v python3 >/dev/null 2>&1; then
    echo "缺 python3（要 ≥ 3.10）" >&2
    exit 2
fi
if ! python3 -c 'import sys; sys.exit(0 if sys.version_info >= (3, 10) else 1)' 2>/dev/null; then
    echo "需要 Python ≥ 3.10，当前是 $(python3 -V 2>&1)。macOS 自带 3.9 不够；用 brew 的 python3，或直接跑 \`just <门禁>\`。" >&2
    exit 2
fi
