#!/usr/bin/env python3
"""可验证家族共享契约校验器（规格见 VERIFIABLE_FAMILY_CONTRACT_ZH.md）。

同一套校验逻辑验四项目样例回执：
- assay    证据封条：sha256(detail || "\\n--split--\\n" || preview)，sealAlgo=v1
- factseal 判定收据：sha256("factseal-gate/v1|op=..|amount_cents=..|pii=0/1")
- kite     策略出处：sha256(canonical policy bytes)，写作 sha256:<hex>
- yucun    保管链：  sha256("prev|item|seq|type|from|to|loc|epoch_ms|sorted evidence")

fail-closed：未知 contract / seal.algo / seal.rule 一律报错，不退回默认算法；
封条不符、链断裂、闸门阈值被违反都判失败。只用标准库，不联网、不读密钥。

用法：
    python3 verify_family_receipts.py family-receipts.sample.json
    python3 verify_family_receipts.py --selftest family-receipts.sample.json
"""

import hashlib
import json
import sys

CONTRACT = "verifiable-family/v1"
GENESIS = "GENESIS"
REQUIRED = ("contract", "kind", "project", "subject", "issued_at",
            "verdict", "seal", "proven", "assumed", "not_covered")


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def seal_input(receipt: dict) -> bytes:
    """按 seal.rule 用各项目原生规则重建封条输入字节。未知 rule 报错。"""
    rule = receipt["seal"].get("rule")
    p = receipt.get("payload") or {}
    if rule == "assay-evidence-v1":
        return (p["detail"].encode() + b"\n--split--\n"
                + p["preview"].encode())
    if rule == "factseal-canonical-op-v1":
        canon = ("factseal-gate/v1|op={op}|amount_cents={amount_cents}"
                 "|pii={pii}").format(
                     op=p["op"], amount_cents=p["amount_cents"],
                     pii=1 if p["contains_pii"] else 0)
        return canon.encode()
    if rule == "kite-policy-digest-v1":
        # digest 覆盖 policy show 打印的 canonical 字节，shasum 可复算
        return p["policy_canonical"].encode()
    if rule == "yucun-movement-v1":
        evidence = ",".join(sorted(p.get("evidence_sha256") or []))
        canon = "|".join([
            p["prev_hash"], p["item_id"], str(p["seq"]), p["type"],
            p["from_state"], p["to_state"], p.get("to_location") or "-",
            str(p["occurred_at_epoch_ms"]), evidence,
        ])
        return canon.encode()
    raise ValueError(f"未知 seal.rule `{rule}`：不猜、不退回默认算法")


def check_gate(receipt: dict) -> list:
    """闸门契约：fail_on 阈值与 findings 计数必须自洽（kite FailOn 语义）。"""
    gate = receipt.get("gate")
    if not gate:
        return []
    errors = gate.get("errors", 0)
    warnings = gate.get("warnings", 0)
    level = gate.get("fail_on")
    if level not in ("none", "error", "warning"):
        return [f"未知 gate.fail_on `{level}`"]
    violated = (level == "error" and errors > 0) or (
        level == "warning" and (errors > 0 or warnings > 0))
    if violated != bool(gate.get("violated")):
        return [f"gate.violated 与阈值 {level} / errors={errors} "
                f"warnings={warnings} 不自洽"]
    return []


def verify(receipt: dict) -> list:
    """返回失败原因列表；空列表 = 通过。"""
    problems = [f"缺必填字段 {k}" for k in REQUIRED if k not in receipt]
    if problems:
        return problems
    if receipt["contract"] != CONTRACT:
        return [f"未知 contract `{receipt['contract']}`"]
    if receipt["kind"] not in ("evidence", "receipt", "gate"):
        problems.append(f"未知 kind `{receipt['kind']}`")
    seal = receipt["seal"]
    if seal.get("algo") != "v1":
        # 与 assay verify_seal / factseal verify_tagged 一致：未知版本报错
        return problems + [f"未知 seal.algo `{seal.get('algo')}`，不退回 v1"]
    try:
        digest = sha256_hex(seal_input(receipt))
    except (ValueError, KeyError) as exc:
        return problems + [f"封条输入重建失败：{exc}"]
    recorded = seal.get("sha256", "")
    recorded = recorded.removeprefix("sha256:")  # kite 写作 sha256:<hex>
    if digest != recorded:
        problems.append("封条与内容不符（内容被改过，或封条不是这份内容的）")
    chain = receipt.get("chain")
    if chain:
        if chain.get("seq") == 1 and chain.get("prev") != GENESIS:
            problems.append("首条 chain.prev 必须是 GENESIS")
        if not chain.get("prev"):
            problems.append("chain.prev 为空")
    problems += check_gate(receipt)
    return problems


def main(argv: list) -> int:
    selftest = "--selftest" in argv
    paths = [a for a in argv[1:] if not a.startswith("--")]
    if not paths:
        print(__doc__)
        return 2
    with open(paths[0], encoding="utf-8") as fh:
        receipts = json.load(fh)
    failed = 0
    for receipt in receipts:
        problems = verify(receipt)
        label = f"{receipt.get('project')}/{receipt.get('kind')}"
        if problems:
            failed += 1
            print(f"FAIL {label}: {'; '.join(problems)}")
        else:
            print(f"PASS {label}: seal={receipt['seal']['sha256'][:23]}...")
    if selftest:
        # 验证必须能失败：逐份篡改 payload，校验必须全部抓住
        import copy
        caught = 0
        for receipt in receipts:
            forged = copy.deepcopy(receipt)
            forged["payload"] = dict(forged["payload"])
            key = next(iter(forged["payload"]))
            forged["payload"][key] = f"{forged['payload'][key]}-tampered" \
                if isinstance(forged["payload"][key], str) else 999999
            if verify(forged):
                caught += 1
            else:
                print(f"SELFTEST FAIL {receipt.get('project')}: "
                      "篡改未被抓住")
        print(f"selftest: {caught}/{len(receipts)} 份篡改被抓住")
        if caught != len(receipts):
            failed += 1
    print(f"{len(receipts) - failed}/{len(receipts)} 通过"
          if not selftest else f"校验失败 {failed} 项")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
