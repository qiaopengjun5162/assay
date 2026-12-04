//! 证据包：把接口原始响应逐字节落盘，并算一个能钉住时点的哈希。
//!
//! 这里刻意不经过任何模型——2026-11-14 实测：`read_url` 读该平台详情页返回 0 字节文档，
//! 模型仍然「抄」出了不存在的数字。存证只能确定性抓取。

use crate::api::CatalogSource;
use crate::model::{Dataset, EvidenceEntry};
use crate::util::{now_iso8601, safe_id};
use crate::Result;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

pub struct EvidenceOutcome {
    pub captured: usize,
    pub total: usize,
}

/// 证据哈希的字节序，全项目**唯一权威定义**：detail ‖ 分隔符 ‖ preview。
///
/// 前端不依赖 core（core 带 ureq/rustls，进 wasm 不值当），所以浏览器重算
/// （`web/src/detail.rs`）、复制给评委的命令（`web/src/verify.rs`）、线上终检
/// （`scripts/verify-live.sh`）各持一份副本。`scripts/check-evidence-marker.sh`
/// 守这三份与本常量逐字一致——漂移时浏览器会把 500 条全判成「被动过」，
/// 而 `verify-evidence` 照样绿。见 D57。
pub const EVIDENCE_SPLIT: &[u8] = b"\n--split--\n";

/// 对两份**原始响应字节**算证据哈希；哈希不经过 JSON 重新序列化（不变量 3）。
///
/// 落盘、复核、测试都调这里。曾经三处各自 `Sha256::new()` + `update`，
/// 改一处不会编译失败，只会让另外两处安静地给出不同的答案。
pub fn evidence_sha256(detail: &[u8], preview: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(detail);
    h.update(EVIDENCE_SPLIT);
    h.update(preview);
    hex(&h.finalize())
}

/// 给问题最多的前 `top` 个数据集各存一份原始响应。
pub fn capture_top(
    items: &[Dataset],
    top: usize,
    out_dir: &str,
    client: &dyn CatalogSource,
    threads: usize,
) -> Result<EvidenceOutcome> {
    let picked = crate::scoring::pick_top(items, top);

    let root = Path::new(out_dir).join("evidence");
    fs::create_dir_all(&root)?;
    let entries: Vec<EvidenceEntry> = crate::util::parallel_fill(0, picked.len(), threads, |i| {
        let d = picked[i];
        match capture_one(d, &root, client) {
            Ok(e) => Some(e),
            Err(err) => {
                eprintln!("  ERR {}: {err}", d.name);
                None
            }
        }
    })
    .into_iter()
    .flatten()
    .collect();
    let index = serde_json::json!({
        "capturedAt": now_iso8601(),
        "source": format!("{}接口原始响应（确定性抓取，不经模型）", client.platform()),
        "api": client.api_label(),
        "total": picked.len(),
        "captured": entries.len(),
        "items": entries,
    });
    fs::write(
        Path::new(out_dir).join("evidence.json"),
        serde_json::to_string_pretty(&index)?,
    )?;
    Ok(EvidenceOutcome {
        captured: entries.len(),
        total: picked.len(),
    })
}

fn capture_one(d: &Dataset, root: &Path, client: &dyn CatalogSource) -> Result<EvidenceEntry> {
    let folder = root.join(safe_id(&d.id));
    fs::create_dir_all(&folder)?;
    let raw_detail = client.detail_raw(&d.id)?;
    let raw_preview = client.preview_raw(&d.id, 10)?;
    // 落盘前脱敏（数据使用协议硬约束）：哈希算的是脱敏后字节，
    // 浏览器/CLI 复核的是脱敏后快照。两者都写进证据包，规则版本可查。
    let (detail, mut rd) = crate::redact::redact_bytes(&raw_detail)?;
    let (preview, rp) = crate::redact::redact_bytes(&raw_preview)?;
    rd.phones += rp.phones;
    rd.id_cards += rp.id_cards;
    rd.names += rp.names;
    rd.addresses += rp.addresses;
    rd.redacted = rd.redacted || rp.redacted;
    fs::write(folder.join("detail.json"), &detail)?;
    fs::write(folder.join("preview.json"), &preview)?;

    let sha = evidence_sha256(&detail, &preview);

    Ok(EvidenceEntry {
        id: d.id.clone(),
        name: d.name.clone(),
        fetched_at: now_iso8601(),
        detail_bytes: detail.len(),
        preview_bytes: preview.len(),
        sha256: sha,
        files: vec![
            format!("evidence/{}/detail.json", safe_id(&d.id)),
            format!("evidence/{}/preview.json", safe_id(&d.id)),
        ],
        redaction: rd.redacted.then_some(rd),
    })
}

pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// 一份证据的复核结论。
pub struct Check {
    pub name: String,
    /// 文件读到了、哈希也算得出来，但和索引记录的不一致
    pub mismatched: bool,
}

pub struct CheckReport {
    pub checks: Vec<Check>,
    /// 索引里识别出的证据条目；0 说明索引格式不对，不能算通过
    pub listed: usize,
    pub matched: usize,
}

impl CheckReport {
    pub fn passed(&self) -> bool {
        self.listed > 0 && self.matched == self.listed
    }
}

/// 复核 `index_path` 索引里的每份证据：重读两个原始文件，按与 `capture_one`
/// 完全相同的字节顺序（detail ‖ 分隔符 ‖ preview）重算哈希，和索引值逐字符比对。
///
/// 这是 `capture_one` 的逆操作。索引接受 `evidence.json`（`items[]`）与
/// `web/data.json`（`datasets[].evidence`）两种形态。
pub fn verify_index(index_path: &Path, evidence_dir: &Path) -> Result<CheckReport> {
    let value: serde_json::Value = serde_json::from_slice(&fs::read(index_path)?)?;
    let mut checks = Vec::new();

    for e in entries(&value) {
        let dir = evidence_dir.join(safe_id(&e.id));
        let mismatched = match (
            fs::read(dir.join("detail.json")),
            fs::read(dir.join("preview.json")),
        ) {
            (Ok(detail), Ok(preview)) => evidence_sha256(&detail, &preview) != e.sha256,
            // 缺文件按「不一致」上报，比沉默略过安全
            _ => true,
        };
        checks.push(Check {
            name: e.name,
            mismatched,
        });
    }

    let listed = checks.len();
    let matched = checks.iter().filter(|c| !c.mismatched).count();
    Ok(CheckReport {
        checks,
        listed,
        matched,
    })
}

/// 从索引里取证据条目。`evidence.json` 的顶层数组本身就是条目，
/// `web/data.json` 的条目嵌在 `datasets[].evidence` 下；两者靠有没有 `sha256` 区分。
fn entries(value: &serde_json::Value) -> Vec<EvidenceEntry> {
    let Some(serde_json::Value::Array(list)) = value.get("items").or_else(|| value.get("datasets"))
    else {
        return Vec::new();
    };
    let nested = !list.first().is_some_and(|v| v.get("sha256").is_some());
    list.iter()
        .filter_map(|d| {
            if nested {
                d.get("evidence").filter(|e| !e.is_null())
            } else {
                Some(d)
            }
        })
        .filter_map(|e| serde_json::from_value::<EvidenceEntry>(e.clone()).ok())
        .filter(|e| !e.sha256.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 来源标注必须跟适配器走，不能写死某一平台（12-05 修的 hzdata 谎报来源）。
    /// 空批次不会调用取数方法，正好只验索引头部的来源字段。
    struct LabelOnlySource(&'static str, &'static str);
    impl CatalogSource for LabelOnlySource {
        fn platform(&self) -> &str {
            self.0
        }
        fn api_label(&self) -> &'static str {
            self.1
        }
        fn catalog_page(&self, _: usize) -> Result<(usize, usize, Vec<crate::CatalogRecord>)> {
            unreachable!()
        }
        fn catalog_all(&self, _: usize) -> Result<Vec<crate::CatalogRecord>> {
            unreachable!()
        }
        fn meta(&self, _: &str) -> Result<crate::api::DatasetMeta> {
            unreachable!()
        }
        fn rows(&self, _: &str, _: usize) -> Result<Vec<Vec<String>>> {
            unreachable!()
        }
        fn rows_from_raw(&self, _: &[u8]) -> Result<Vec<Vec<String>>> {
            unreachable!()
        }
        fn detail_raw(&self, _: &str) -> Result<Vec<u8>> {
            unreachable!()
        }
        fn preview_raw(&self, _: &str, _: usize) -> Result<Vec<u8>> {
            unreachable!()
        }
    }

    #[test]
    fn evidence_source_comes_from_adapter_not_hardcoded() {
        let dir = tmp("source-label");
        let mut src = LabelOnlySource(
            "赛事受限开放数据（hzdata）",
            "https://hzdata.coze.site/api/tables",
        );
        capture_top(&[], 10, dir.to_str().unwrap(), &src, 1).unwrap();
        src.0 = "另一个平台";
        src.1 = "https://example.org/api/other";
        capture_top(&[], 10, dir.to_str().unwrap(), &src, 1).unwrap();
        // 第二次已经覆盖，索引里必须是第二个适配器的话——不是写死的浙江。
        let index: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join("evidence.json")).unwrap()).unwrap();
        assert_eq!(
            index["source"],
            "另一个平台接口原始响应（确定性抓取，不经模型）"
        );
        assert_eq!(index["api"], "https://example.org/api/other");
    }

    fn entry(id: &str, sha: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id, "name": format!("数据集 {id}"), "fetchedAt": "2026-11-14T21:33:45+08:00",
            "detailBytes": 3, "previewBytes": 5, "sha256": sha,
            "files": [format!("evidence/{}/detail.json", safe_id(id))],
        })
    }

    /// 写两份证据文件，返回 (索引路径, 证据目录)；`sha` 用 capture_one 的同一算法算。
    fn fixture(dir: &Path, tampered: bool) -> (std::path::PathBuf, std::path::PathBuf) {
        let root = dir.join("evidence");
        let mut items = Vec::new();
        for id in ["aaa", "bbb"] {
            let folder = root.join(safe_id(id));
            fs::create_dir_all(&folder).unwrap();
            let mut detail = format!(r#"{{"id":"{id}"}}"#).into_bytes();
            let preview = format!(r#"{{"rows":["{id}"]}}"#).into_bytes();
            let sha = evidence_sha256(&detail, &preview);
            if tampered && id == "bbb" {
                detail.push(b' ');
            }
            fs::write(folder.join("detail.json"), &detail).unwrap();
            fs::write(folder.join("preview.json"), &preview).unwrap();
            items.push(entry(id, &sha));
        }
        let index = dir.join("evidence.json");
        fs::write(
            &index,
            serde_json::to_vec(&serde_json::json!({ "items": items })).unwrap(),
        )
        .unwrap();
        (index, root)
    }

    fn tmp(name: &str) -> crate::testtmp::TmpDir {
        crate::testtmp::TmpDir::new(&format!("evidence-{name}"))
    }

    #[test]
    fn evidence_sha256_pins_the_legacy_byte_order() {
        // D57：这是迁移前 `detail ‖ b"\n--split--\n" ‖ preview` 对下面两份字节
        // 算出的值，写死成 golden。改了字节序却没重跑产物时，这里当场红；
        // 不重写一遍算法，避免测试里又多出第二份分隔符定义。
        let sha = evidence_sha256(br#"{"id":"a"}"#, br#"{"rows":[1]}"#);
        assert_eq!(
            sha,
            "b7f5ee76b2da07ec6cfd488a454c71722751b04bb71645369b0f128d6cf8778e"
        );
    }

    #[test]
    fn intact_evidence_passes() {
        let dir = tmp("intact");
        let (index, root) = fixture(&dir, false);
        let report = verify_index(&index, &root).unwrap();
        assert_eq!(report.listed, 2);
        assert_eq!(report.matched, 2);
        assert!(report.passed());
    }

    #[test]
    fn one_byte_extra_fails() {
        let dir = tmp("tampered");
        let (index, root) = fixture(&dir, true);
        let report = verify_index(&index, &root).unwrap();
        assert_eq!(report.matched, 1);
        assert!(!report.passed());
        assert!(report
            .checks
            .iter()
            .any(|c| c.mismatched && c.name == "数据集 bbb"));
    }

    #[test]
    fn missing_file_fails() {
        let dir = tmp("missing");
        let (index, root) = fixture(&dir, false);
        fs::remove_file(root.join("aaa").join("preview.json")).unwrap();
        let report = verify_index(&index, &root).unwrap();
        assert_eq!(report.matched, 1);
        assert!(!report.passed());
    }

    #[test]
    fn data_json_nested_entries_are_read() {
        let dir = tmp("nested");
        let (_, root) = fixture(&dir, false);
        let index = dir.join("data.json");
        let ev = entry("ccc", &hex(&Sha256::digest(b"")));
        fs::write(
            &index,
            serde_json::to_vec(&serde_json::json!({
                "datasets": [
                    { "id": "aaa", "evidence": ev },
                    { "id": "bbb", "evidence": serde_json::Value::Null },
                ]
            }))
            .unwrap(),
        )
        .unwrap();
        let report = verify_index(&index, &root).unwrap();
        assert_eq!(report.listed, 1, "null evidence 与无证据条目都要跳过");
    }

    #[test]
    fn empty_index_is_not_a_pass() {
        let dir = tmp("empty");
        let index = dir.join("evidence.json");
        fs::write(&index, br#"{"items":[]}"#).unwrap();
        let report = verify_index(&index, &dir).unwrap();
        assert_eq!(report.listed, 0);
        assert!(!report.passed());
    }

    #[test]
    fn unreachable_index_is_an_error() {
        let dir = tmp("nope");
        assert!(verify_index(&dir.join("missing.json"), &dir).is_err());
    }
}
