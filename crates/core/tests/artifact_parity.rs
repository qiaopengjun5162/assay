//! 入库产物与当前代码的**同形检查**。
//!
//! 为什么需要这一层：`web/data.json`、`web/reports/*.md` 是随仓库发布的快照，
//! 由 `assay export` 生成后提交。它们不在编译路径上，所以**代码改了字段名，
//! 产物不会跟着变，也不会有人发现**——直到某个读者按代码的字段名去取值，
//! 拿到 `null` 却以为是「这个部门没有样例」。
//!
//! 真实发生过：`dept_object` 曾把部门平均空值率输出成 `empty_avg`，后来改成
//! `emptyAvg` 并给 `DeptStat.empty_avg` 加了 `skip_serializing`，但入库的
//! `web/data.json` 没重跑。前端加了一行 `alias = "empty_avg"` 兜住，于是
//! 「发布的契约」与「代码的行为」长期不是一回事，而没有任何检查会红。
//!
//! 这里查三处：`summary.byDept`（每个部门）、`checks`（数组 + 顺序 + 分母）、
//! `history`（每个点）。产物漂移时它会红，逼你重跑 `just export`，
//! 而不是再加一层 alias 把差异藏起来。
//!
//! 没 checkout 数据（只跑窄范围单测）时整组跳过，不制造假失败。

use assay_core::model::DeptStat;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    // CARGO_MANIFEST_DIR = crates/core
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("仓库根目录")
}

/// 读入库的 `web/data.json`。不存在就返回 `None`（调用方跳过）。
fn read_shipped() -> Option<Value> {
    let path = repo_root().join("web/data.json");
    let Ok(raw) = std::fs::read_to_string(&path) else {
        eprintln!("跳过：{} 不存在", path.display());
        return None;
    };
    Some(serde_json::from_str(&raw).expect("web/data.json 必须是合法 JSON"))
}

/// 取对象的一层键名。
fn keys_of(v: &Value) -> BTreeSet<String> {
    v.as_object().expect("必须是对象").keys().cloned().collect()
}

#[test]
fn shipped_data_json_by_dept_matches_current_key_style() {
    let Some(data) = read_shipped() else { return };
    let by_dept = data
        .get("summary")
        .and_then(|s| s.get("byDept"))
        .and_then(|d| d.as_object())
        .expect("summary.byDept 必须是对象");

    let sample = DeptStat::default();
    let want = keys_of(
        &serde_json::to_value(assay_core::aggregate::dept_object(&sample).expect("可序列化"))
            .expect("可转 JSON"),
    );

    let mut bad: Vec<(String, Vec<String>)> = Vec::new();
    for (dept, obj) in by_dept {
        let got = keys_of(obj);
        if got != want {
            let diff: Vec<String> = want.symmetric_difference(&got).cloned().collect();
            bad.push((dept.clone(), diff));
        }
    }

    assert!(
        bad.is_empty(),
        "入库的 web/data.json 有 {} / {} 个部门的字段名与当前代码不一致，\
         说明产物没重跑（`just report && just export 500 web/data.json`）。\n\
         期望键：{want:?}\n前 3 个不一致：{:#?}",
        bad.len(),
        by_dept.len(),
        &bad[..bad.len().min(3)]
    );
}

/// `checks` 的形状由 `checks::CheckRow` 决定，**顺序**由 `checks::ALL` 决定。
///
/// 这两件事原先都埋在 `export.rs` 的一个 `json!` 字面量里：`Check` 加字段时
/// 导出不会跟着变，产物悄悄少一个键，没有编译错误，读者拿到 `undefined`。
/// 顺序也是契约——页面按顺序印，讲稿会说「第几条」。
#[test]
fn shipped_data_json_checks_match_registry() {
    let Some(data) = read_shipped() else { return };
    let shipped = data
        .get("checks")
        .and_then(|c| c.as_array())
        .expect("checks 必须是数组");

    let want = keys_of(
        &serde_json::to_value(assay_core::checks::CheckRow::new(
            &assay_core::checks::ALL[0],
            0,
            0,
        ))
        .expect("CheckRow 可序列化"),
    );
    for (i, row) in shipped.iter().enumerate() {
        assert_eq!(
            keys_of(row),
            want,
            "checks[{i}] 的键与 CheckRow 不一致：产物没重跑，或有人又在 export 里手写 json!"
        );
    }

    let ids: Vec<&str> = shipped
        .iter()
        .map(|r| r.get("id").and_then(Value::as_str).unwrap_or("<缺 id>"))
        .collect();
    let want_ids: Vec<&str> = assay_core::checks::ALL.iter().map(|c| c.id).collect();
    assert_eq!(
        ids, want_ids,
        "checks 的 id 顺序必须与 checks::ALL 一致（页面按顺序印，讲稿会点「第几条」）"
    );

    // `of` 是本批体检总数，必须每行相同——不同说明有人按分片算了分母。
    let ofs: BTreeSet<u64> = shipped
        .iter()
        .filter_map(|r| r.get("of").and_then(Value::as_u64))
        .collect();
    assert_eq!(
        ofs.len(),
        1,
        "checks[].of 出现了 {} 种值 {ofs:?}：分母必须只有本批总数一个",
        ofs.len()
    );
}

/// 证明必须是证据的**子集**：有 `proof` 就必有 `evidence`。
///
/// 不变量 5 写的是「报告集合 == 证据集合（500/500），证明是其中的子集（391）」。
/// 这个关系原先只靠生成顺序保证（`proof` 只在有 `preview.json` 时才填），
/// 产物里没有第二道检查——重构 `export` 时给某个数据集补了证明却漏了证据，
/// 页面会显示「有证明、点进去 404」，而所有门禁仍全绿。
///
/// 同时钉住「证明不能整体消失」：子集关系对空集恒成立，所以只有子集断言时，
/// 有人把证明功能关掉（0 条）门禁也不会红——那等于让一条不变量静默失效。
/// 判定「证明 ⊆ 证据」。返回 `(证明数, 证据数)`；违规时返回人话原因。
///
/// 拆成纯函数是为了能拿合成数据反向验证它真的会红——只对入库产物断言的检测器，
/// 换个失败形态就没人知道它守不守得住。
fn proof_subset_problem(rows: &[Value]) -> Result<(usize, usize), String> {
    let mut with_evidence = 0usize;
    let mut proofs = 0usize;
    let mut orphans: Vec<&str> = Vec::new();

    for row in rows {
        let has_evidence = row.get("evidence").is_some_and(|v| !v.is_null());
        if has_evidence {
            with_evidence += 1;
        }
        let Some(proof) = row.get("proof").filter(|v| !v.is_null()) else {
            continue;
        };
        let id = row.get("id").and_then(Value::as_str).unwrap_or("<缺 id>");
        if !has_evidence {
            orphans.push(id);
        }
        // 证明挂在别的数据集上，比「没有证明」更坏：读者点开看到的是别人的数。
        if let Some(pid) = proof.get("id").and_then(Value::as_str) {
            if pid != id {
                return Err(format!(
                    "数据集的 proof.id 与自身 id 不一致（{id} vs {pid}）：证明挂错了行"
                ));
            }
        }
        proofs += 1;
    }

    if !orphans.is_empty() {
        return Err(format!(
            "有 {} 个数据集带证明却没有证据（证明 ⊆ 证据 被破坏），前 3 个：{:?}",
            orphans.len(),
            &orphans[..orphans.len().min(3)]
        ));
    }
    if with_evidence > 0 && proofs == 0 {
        return Err(format!(
            "本批有 {with_evidence} 个数据集存了证据，却一条证明都没有：\
             证明生成被整体关掉了。子集关系对空集恒成立，所以这条断言必须单独存在"
        ));
    }
    Ok((proofs, with_evidence))
}

#[test]
fn shipped_data_json_proof_is_subset_of_evidence() {
    let Some(data) = read_shipped() else { return };
    let rows = data
        .get("datasets")
        .and_then(Value::as_array)
        .expect("datasets 必须是数组");
    let (proofs, evidence) = proof_subset_problem(rows).unwrap_or_else(|e| panic!("{e}"));
    eprintln!("证明 ⊆ 证据：{proofs} / {evidence}");
}

/// 反向自测：四种坏形态必须都判红。跟 `gate-negative.sh` 同一个道理——
/// 没被破坏过一次的门禁，不能说它有约束力。
#[test]
fn proof_subset_checker_has_teeth() {
    let row = |id: &str, evidence: bool, proof_id: Option<&str>| {
        let mut v = serde_json::json!({"id": id});
        if evidence {
            v["evidence"] = serde_json::json!({"sha256": "deadbeef"});
        }
        if let Some(pid) = proof_id {
            v["proof"] = serde_json::json!({"id": pid});
        }
        v
    };

    // 正常：三条都在证据里，其中两条有证明。
    let ok = vec![
        row("a", true, Some("a")),
        row("b", true, Some("b")),
        row("c", true, None),
    ];
    assert_eq!(proof_subset_problem(&ok).unwrap(), (2, 3));

    // 证明没有证据。
    let err = proof_subset_problem(&[row("a", false, Some("a"))]).unwrap_err();
    assert!(err.contains("证明 ⊆ 证据"), "报错没说清是哪条不变量：{err}");

    // 证明挂错行。
    let err = proof_subset_problem(&[row("a", true, Some("b"))]).unwrap_err();
    assert!(err.contains("挂错了行"), "报错没说清是挂错行：{err}");

    // 有证据但证明整体消失（空集恒满足子集，最容易被漏掉的一种）。
    let err = proof_subset_problem(&[row("a", true, None)]).unwrap_err();
    assert!(
        err.contains("一条证明都没有"),
        "报错没说清是证明被关掉：{err}"
    );

    // 空批次不判红：没 checkout 数据时不该制造假失败。
    assert_eq!(proof_subset_problem(&[]).unwrap(), (0, 0));
}

/// 不变量 2：证明对象 = 存证对象。
///
/// 命题里的样例指纹必须能**由证据文件重算出来**。这是「证的是已落盘的
/// `preview.json`」唯一可判定的证据：只要指纹对得上，就说明证明不是拿现场
/// 重抓的数据生成的；对不上就说明证明和证据不是同一份字节，而 `proofs`
/// 门禁（内核 PASS）对这件事完全无感。
///
/// 路径取自产物自己的 `evidence.files`，不复刻 `safe_id` 的转义规则——
/// 转义规则改了而产物没重跑时，这条也会跟着红。
#[test]
fn shipped_proof_fingerprint_matches_evidence_bytes() {
    let Some(data) = read_shipped() else { return };
    let rows = data
        .get("datasets")
        .and_then(Value::as_array)
        .expect("datasets 必须是数组");

    let root = repo_root();
    let mut checked = 0usize;
    let mut bad: Vec<String> = Vec::new();

    for row in rows {
        let Some(proof) = row.get("proof").filter(|v| !v.is_null()) else {
            continue;
        };
        let id = row.get("id").and_then(Value::as_str).unwrap_or("<缺 id>");
        let Some(want) = proof.get("sha256").and_then(Value::as_str) else {
            bad.push(format!("{id}：proof 缺 sha256"));
            continue;
        };
        let preview = row
            .get("evidence")
            .and_then(|e| e.get("files"))
            .and_then(Value::as_array)
            .and_then(|files| {
                files
                    .iter()
                    .filter_map(Value::as_str)
                    .find(|f| f.ends_with("/preview.json"))
            });
        let Some(preview) = preview else {
            bad.push(format!("{id}：证据里没有 preview.json"));
            continue;
        };
        let bytes = match std::fs::read(root.join("web").join(preview)) {
            Ok(b) => b,
            Err(e) => {
                bad.push(format!("{id}：读不了 {preview}（{e}）"));
                continue;
            }
        };
        let v: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(e) => {
                bad.push(format!("{id}：{preview} 不是合法 JSON（{e}）"));
                continue;
            }
        };
        let got = assay_core::proof::fingerprint(&assay_core::api::preview_rows(&v));
        if got != want {
            bad.push(format!(
                "{id}：指纹对不上（证明 {}… / 证据重算 {}…）——证明不是这份存证生成的",
                &want[..want.len().min(12)],
                &got[..got.len().min(12)]
            ));
            continue;
        }
        checked += 1;
    }

    assert!(
        bad.is_empty(),
        "{} 条证明与证据对不上，前 3 条：{:#?}",
        bad.len(),
        &bad[..bad.len().min(3)]
    );
    eprintln!("证明指纹与证据字节一致：{checked} 条");
}

/// 指纹对内容敏感，否则上面那条断言就是空转。
#[test]
fn proof_fingerprint_changes_with_one_cell() {
    let a = vec![vec!["部门".to_string()], vec!["民宗委".to_string()]];
    let mut b = a.clone();
    b[1][0].push('。');
    assert_ne!(
        assay_core::proof::fingerprint(&a),
        assay_core::proof::fingerprint(&b),
        "改一个字符指纹却没变：说明指纹没算进内容"
    );
}

/// `history` 每项的键由 `history::Point` 的 serde 派生决定。
///
/// 日志是**手工追加**的历史，键名漂移不会报错，只会让曲线画不出来
/// （前端反序列化失败 → 一个点都不显示 → 看着像「还没攒够数据」）。
#[test]
fn shipped_data_json_history_matches_point_shape() {
    let Some(data) = read_shipped() else { return };
    let Some(log) = data.get("history").and_then(|h| h.as_array()) else {
        panic!("data.json 必须有 history 数组（空数组也行，但不能缺）")
    };
    if log.is_empty() {
        eprintln!("跳过：history 为空，还没有任何历史点");
        return;
    }
    let sample = assay_core::history::Point {
        date: "1970-01-01".into(),
        platform: None,
        audited: 0,
        with_preview: 0,
        lag_over90: 0,
        mismatch: 0,
        all_empty: 0,
        stopped: 0,
        empty_over30: 0,
    };
    let want = keys_of(&serde_json::to_value(&sample).expect("Point 可序列化"));
    for (i, p) in log.iter().enumerate() {
        assert_eq!(
            keys_of(p),
            want,
            "history[{i}] 的键与 history::Point 不一致：日志与代码的字段对不上了"
        );
    }
}
