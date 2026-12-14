//! 证据包：把接口原始响应逐字节落盘，并算一个能钉住时点的哈希。
//!
//! 这里刻意不经过任何模型——2026-11-14 实测：`read_url` 读该平台详情页返回 0 字节文档，
//! 模型仍然「抄」出了不存在的数字。存证只能确定性抓取。

use crate::api::CatalogSource;
use crate::model::{Dataset, EvidenceEntry, SealRanges};
use crate::util::{now_iso8601, safe_id};
use crate::Result;
// 样例请求的条数。存证、证明与浏览器里的实时判定必须用同一个数，否则三方拿到的
// 不是同一张表，指纹对不上。实现在 `assay-judge::source`，这里 re-export 保持
// `crate::evidence::PREVIEW_SIZE` 的路径不变。
pub use assay_judge::source::PREVIEW_SIZE;

/// 哈希的十六进制编码。实现在 `assay-judge::util`，这里 re-export。
///
/// `crate::evidence::hex` 的既有调用点（`single.rs` / `proof.rs`）一个都不用改。
/// 同一个概念只留一份实现：`pack.rs` 里曾有一份私有副本，写的不是同一套写法
/// （`push_str(&format!)` 而非 `write!`），输出一样所以没人发现——但「大小写」
/// 「位数」这类细节一旦分叉，只有当产物哈希真的对不上时才看得见。
pub use crate::util::hex;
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

/// 封条算法版本。产物里写进 `sealAlgo`，复核时按它选算法。
///
/// 为什么要有版本号：封条哈希的**输入**不只取决于原始字节——脱敏规则变一次
/// （比如多识别一类 PII），同一份响应算出的哈希就变了。没有版本号时，这种变化
/// 的表现是「所有旧证据突然不一致」或者更糟：新旧混着用同一个算法去比，
/// 一部分安静地通过。版本号让「这是哪一版算法算的」成为产物里的事实。
pub const SEAL_ALGO_V1: &str = "v1";

/// 按封条声明的算法校验一段证据。
///
/// - 没有声明（老产物）→ 按 `v1` 校验，因为那时只有 v1
/// - 声明 `v1` → 重算并比对
/// - 声明了别的版本 → **报错**，不猜、不退回 v1。退回会让「换了算法」变成
///   一次沉默的通过；报错至少让人知道自己手里拿的是新版本产物。
pub fn verify_seal(
    recorded_algo: Option<&str>,
    recorded_sha: &str,
    detail: &[u8],
    preview: &[u8],
) -> Result<bool> {
    match recorded_algo.unwrap_or(SEAL_ALGO_V1) {
        SEAL_ALGO_V1 => Ok(evidence_sha256(detail, preview) == recorded_sha),
        other => Err(crate::Error::Other(format!(
            "封条算法版本 `{other}` 无法识别（本程序只认 `{SEAL_ALGO_V1}`）：产物可能来自更新的版本，请用生成它的那一版程序复核"
        ))),
    }
}

/// 对两份**原始响应字节**算证据哈希；哈希不经过 JSON 重新序列化（不变量 3）。
///
/// 落盘、复核、测试都调这里。曾经三处各自 `Sha256::new()` + `update`，
/// 改一处不会编译失败，只会让另外两处安静地给出不同的答案。
///
/// # 示例
///
/// ```
/// use assay_core::evidence::evidence_sha256;
///
/// let a = evidence_sha256(b"{\"x\":1}", b"{\"y\":2}");
/// assert_eq!(a.len(), 64);
///
/// // 顺序有意义：把两份字节对调，哈希就变——这正是「同一次抓取」能成立的前提。
/// assert_ne!(a, evidence_sha256(b"{\"y\":2}", b"{\"x\":1}"));
/// ```
pub fn evidence_sha256(detail: &[u8], preview: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(detail);
    h.update(EVIDENCE_SPLIT);
    h.update(preview);
    hex(&h.finalize())
}

/// 封条输入里两段字节的位置。**与 [`evidence_sha256`] 同一份布局**，
/// 改一处就必须改另一处——所以两者挤在一起，中间不许插别的东西。
///
/// # 示例
///
/// ```
/// use assay_core::evidence::{seal_ranges, EVIDENCE_SPLIT};
///
/// let r = seal_ranges(10, 4);
/// assert_eq!(r.detail, [0, 10]);
/// assert_eq!(r.preview[0], 10 + EVIDENCE_SPLIT.len());
/// assert_eq!(r.preview[1], 10 + EVIDENCE_SPLIT.len() + 4);
/// ```
#[must_use]
pub fn seal_ranges(detail_len: usize, preview_len: usize) -> SealRanges {
    let preview_start = detail_len + EVIDENCE_SPLIT.len();
    SealRanges {
        detail: [0, detail_len],
        preview: [preview_start, preview_start + preview_len],
    }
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

    // 存证之前先确认「这批是本源的产物」：混源时对方的错误响应会被当成证据存下来，
    // 而且哈希完全对得上——它没有坏，只是不是我们以为的东西。
    // 平台名与源类型都查（`check_source_matches_run`），本地源可以叫成在线平台的名字。
    crate::audit::check_source_matches_run(out_dir, client)?;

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
    // 先要出处，再落盘、再取字节：适配器交代不了「这条从哪个请求来」就不该存证。
    // 存一份只有哈希、没有出处的证据，等于让人对着一个数猜它是怎么来的（D79）。
    // 顺序也有讲究——拒绝必须发生在建目录之前，否则会留下一个空的
    // `evidence/<id>/`，下一次跑批看到它还得猜「这是抓了一半还是没抓」。
    let detail_request = client.detail_request(&d.id).ok_or_else(|| {
        crate::Error::Other(format!(
            "{} 没有给出详情请求地址：证据必须能交代出处，不能只留一个哈希",
            client.platform()
        ))
    })?;
    let preview_request = client.preview_request(&d.id, PREVIEW_SIZE).ok_or_else(|| {
        crate::Error::Other(format!(
            "{} 没有给出样例请求地址：证据必须能交代出处，不能只留一个哈希",
            client.platform()
        ))
    })?;
    let folder = root.join(safe_id(&d.id));
    fs::create_dir_all(&folder)?;
    let raw_detail = client.detail_raw(&d.id)?;
    let raw_preview = client.preview_raw(&d.id, PREVIEW_SIZE)?;
    // 落盘前脱敏（数据使用协议硬约束）：哈希算的是脱敏后字节，
    // 浏览器/CLI 复核的是脱敏后快照。两者都写进证据包，规则版本可查。
    let (detail, mut rd) = crate::redact::redact_bytes(&raw_detail)?;
    let (preview, rp) = crate::redact::redact_bytes(&raw_preview)?;
    rd.phones += rp.phones;
    rd.id_cards += rp.id_cards;
    rd.names += rp.names;
    rd.addresses += rp.addresses;
    rd.redacted = rd.redacted || rp.redacted;
    let same_bytes = detail == preview;
    let identity = if same_bytes {
        ByteIdentity::Identical
    } else {
        ByteIdentity::Distinct
    };
    write_pair(&folder, &detail, &preview, identity)?;

    let sha = evidence_sha256(&detail, &preview);
    // 区间算在**脱敏后**的字节上——哈希也是。原始响应没进封条，不记它的区间。
    let ranges = seal_ranges(detail.len(), preview.len());

    Ok(EvidenceEntry {
        id: d.id.clone(),
        name: d.name.clone(),
        fetched_at: now_iso8601(),
        detail_bytes: detail.len(),
        preview_bytes: preview.len(),
        sha256: sha,
        seal_algo: Some(SEAL_ALGO_V1.to_string()),
        files: vec![
            format!("evidence/{}/detail.json", safe_id(&d.id)),
            format!("evidence/{}/preview.json", safe_id(&d.id)),
        ],
        same_bytes,
        redaction: rd.redacted.then_some(rd),
        detail_request: Some(detail_request),
        preview_request: Some(preview_request),
        seal_ranges: Some(ranges),
    })
}

/// 两段字节的同异关系。决定 `write_pair` 落盘方式。
///
/// 之前 `write_pair(..., same: bool)`（Clean Code Ch.3.7）：
/// `same=true` 与 `same=false` 下的“写 preview”一步完全不同（硬链接 vs 新写），
/// 一个 bool 担不起这个分叉。换 enum 后两条落盘形态在签名上就能看见。
#[derive(Clone, Copy, PartialEq, Eq)]
enum ByteIdentity {
    /// detail 与 preview 逐字节相同，可试硬链接。
    Identical,
    /// 两段不同，各自写一份。
    Distinct,
}

/// 落盘两个数据段。两段**逐字节相同**时只存一份，第二个名字做成硬链接：
/// 磁盘上占一份空间，而 `detail.json` / `preview.json` 两个名字都还在。
///
/// 为什么不改成「只写一个文件、索引里少列一项」：`proof`（不变量 2 的读入口）、
/// 单数据集报告、给评委的手动复核命令全都按这两个名字读。少写一个文件，就得
/// 让这些读者去猜「缺的那个是不是去重的结果」——猜错一次，要么把正常证据判成
/// 缺文件，要么把真缺失当成去重放过。两个名字都在，读者一个都不用改。
///
/// 硬链接只在同一文件系统内成立。不支持时退化成两份普通文件：体积回到原样，
/// 校验口径不变。**宁可多占空间，也不伪造「只存一份」**——索引里的
/// `sameBytes` 写的是「两段字节相同」这个事实，不承诺底层一定省了空间。
fn write_pair(folder: &Path, detail: &[u8], preview: &[u8], identity: ByteIdentity) -> Result<()> {
    let dpath = folder.join("detail.json");
    let ppath = folder.join("preview.json");
    // 先删 preview 再写 detail：重新抓取时 ppath 可能是指向 dpath 的硬链接
    // （同一 inode），此时 `fs::write(dpath)` 会顺着链接把旧 preview 一起改掉。
    fs::remove_file(&ppath).ok();
    fs::write(&dpath, detail)?;
    match identity {
        ByteIdentity::Identical => {
            if fs::hard_link(&dpath, &ppath).is_err() {
                fs::write(&ppath, preview)?;
            }
        }
        ByteIdentity::Distinct => fs::write(&ppath, preview)?,
    }
    Ok(())
}

/// 一份证据的复核结论。
pub struct Check {
    pub name: String,
    /// 文件读到了、哈希也算得出来，但和索引记录的不一致
    pub mismatched: bool,
    /// 不一致的具体原因。`None` 表示一致。
    ///
    /// 分原因不是为了好看：`verify-evidence` 以前只会说「缺文件或哈希不符」，
    /// 于是一份**文件在、哈希对、字节区间却被改过**的证据会被说成「缺文件」，
    /// 读者按字面去补文件，补完还是红。
    pub reason: Option<String>,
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

/// 把区间写成人能对照文件看的形状：`detail[0..10] preview[29..33]`。
fn show_ranges(r: &SealRanges) -> String {
    format!(
        "detail[{}..{}] preview[{}..{}]",
        r.detail[0], r.detail[1], r.preview[0], r.preview[1]
    )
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
        let (mismatched, reason) = match (
            fs::read(dir.join("detail.json")),
            fs::read(dir.join("preview.json")),
        ) {
            // 未知算法版本会在这里返回 Err，整批复核中止并点名是哪一条——
            // 把它算成「不一致」会让人以为证据被动过，实际是程序版本旧了。
            (Ok(detail), Ok(preview)) => {
                let sealed = verify_seal(e.seal_algo.as_deref(), &e.sha256, &detail, &preview)
                    .map_err(|err| {
                        crate::Error::Other(format!("证据 {}（{}）：{err}", e.name, e.id))
                    })?;
                if !sealed {
                    (true, Some("哈希与索引不符".to_string()))
                } else if let Some(recorded) = e.seal_ranges {
                    // 哈希对得上只证明「这段字节没被改」，不证明「整份文件都进了哈希」。
                    // 区间是后者的证据：拿文件实际长度重算一遍，对不上就点名。
                    let actual = seal_ranges(detail.len(), preview.len());
                    if recorded == actual {
                        (false, None)
                    } else {
                        (
                            true,
                            Some(format!(
                                "字节区间与文件不符：索引写 {}，实际是 {}",
                                show_ranges(&recorded),
                                show_ranges(&actual)
                            )),
                        )
                    }
                } else {
                    // 老产物没有区间（那时只记长度）。不补、不猜，就是不判这一项。
                    (false, None)
                }
            }
            // 缺文件按「不一致」上报，比沉默略过安全
            _ => (true, Some("缺 detail.json 或 preview.json".to_string())),
        };
        checks.push(Check {
            name: e.name,
            mismatched,
            reason,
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
    ///
    /// 老产物没有 `sealAlgo`：按 v1 校验，且必须通过。
    ///
    /// 这是升级路径的硬约束——不然一改版本，历史证据包全被判成「被动过」，
    /// 评审只会得出「你们自己都验不过」的结论。
    #[test]
    fn legacy_seal_without_algo_still_verifies_as_v1() {
        let d = b"{\"a\":1}";
        let p = b"{\"b\":2}";
        let sha = evidence_sha256(d, p);
        assert!(verify_seal(None, &sha, d, p).unwrap());
        assert!(verify_seal(Some("v1"), &sha, d, p).unwrap());
        // 字节被改过 → 不一致（不是错误）
        assert!(!verify_seal(None, &sha, d, b"{\"b\":3}").unwrap());
    }

    /// 认不出的版本必须显式报错：退回 v1 会把「换了算法」变成一次沉默的通过。
    #[test]
    fn unknown_seal_version_is_an_error_not_a_pass() {
        let (d, p) = (b"x", b"y");
        let sha = evidence_sha256(d, p);
        let err = verify_seal(Some("v9"), &sha, d, p).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("v9"), "报错要点名版本：{msg}");
        assert!(
            msg.contains("无法识别"),
            "报错要说清是「不认识这个版本」而不是「证据不一致」：{msg}"
        );
    }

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

    /// 详情与样例各返回一份可控字节的源：`detail == preview` 就是「同响应」。
    struct PairSource {
        detail: Vec<u8>,
        preview: Vec<u8>,
    }

    impl CatalogSource for PairSource {
        fn platform(&self) -> &str {
            "测试平台"
        }
        fn api_label(&self) -> &'static str {
            "https://example.org/api/pair"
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
            Ok(self.detail.clone())
        }
        fn preview_raw(&self, _: &str, _: usize) -> Result<Vec<u8>> {
            Ok(self.preview.clone())
        }
        // 出处是证据的必要条件（D79），测试桩也得交代，不能靠默认值蒙过去。
        fn detail_request(&self, id: &str) -> Option<crate::model::EvidenceRequest> {
            Some(crate::model::EvidenceRequest {
                method: "GET".into(),
                url: format!("{}#detail/{id}", self.api_label()),
                body: None,
            })
        }
        fn preview_request(&self, id: &str, size: usize) -> Option<crate::model::EvidenceRequest> {
            Some(crate::model::EvidenceRequest {
                method: "GET".into(),
                url: format!("{}#preview/{id}?size={size}", self.api_label()),
                body: None,
            })
        }
    }

    fn one(id: &str) -> Dataset {
        Dataset {
            id: id.to_string(),
            name: format!("样例 {id}"),
            // pick_top 只挑有样例的数据集，没有这一位会被静默筛掉，
            // 测试就变成「什么都没抓、什么都没断言」的假绿
            has_preview: 1,
            ..Default::default()
        }
    }

    fn capture(dir: &Path, src: &PairSource) -> serde_json::Value {
        let out = capture_top(&[one("s1")], 1, dir.to_str().unwrap(), src, 1).unwrap();
        assert_eq!(
            out.captured, 1,
            "抓取失败时索引是空的，后面的断言都会变成空转"
        );
        serde_json::from_slice(&fs::read(dir.join("evidence.json")).unwrap()).unwrap()
    }

    /// 混源必须拒：A 源跑出的 items + B 源取证据 = 把 B 的错误响应存成证据，
    /// 哈希还完全对得上（T040 期间实际踩到）。
    #[test]
    fn capturing_from_another_source_is_refused() {
        let dir = tmp("mixed-source");
        fs::write(
            dir.join("run.json"),
            serde_json::json!({
                "schema": "assay-run/v1",
                "platform": "甲平台",
                "catalogTotal": 1,
            })
            .to_string(),
        )
        .unwrap();

        // `EvidenceOutcome` 没派生 Debug，用 match 而不是 expect_err。
        let err = match capture_top(
            &[one("s1")],
            1,
            dir.to_str().unwrap(),
            &PairSource {
                detail: b"{}".to_vec(),
                preview: b"{}".to_vec(),
            },
            1,
        ) {
            Ok(_) => panic!("换源取证据必须拒绝"),
            Err(e) => e,
        }
        .to_string();
        assert!(err.contains("甲平台"), "要点名产物里的源：{err}");
        assert!(err.contains("测试平台"), "要点名当前源：{err}");
        assert!(
            !dir.join("evidence").join(safe_id("s1")).exists(),
            "拒绝要发生在落盘之前"
        );
    }

    /// 适配器交代不了出处，就别存证：宁可抓不到，也不要一份「只有哈希、
    /// 说不清从哪来」的证据。这是 T095 的硬约束，不是建议。
    #[test]
    fn a_source_without_request_url_cannot_produce_evidence() {
        struct NoUrlSource;
        impl CatalogSource for NoUrlSource {
            fn platform(&self) -> &str {
                "无出处平台"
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
                Ok(b"{}".to_vec())
            }
            fn preview_raw(&self, _: &str, _: usize) -> Result<Vec<u8>> {
                Ok(b"{}".to_vec())
            }
        }

        let dir = tmp("no-url");
        let root = dir.join("evidence");
        fs::create_dir_all(&root).unwrap();
        let err = capture_one(&one("s1"), &root, &NoUrlSource)
            .expect_err("没有请求地址必须拒绝，不能悄悄存一份无出处的证据")
            .to_string();
        assert!(
            err.contains("没有给出") && err.contains("出处"),
            "报错要说清缺的是出处：{err}"
        );
        assert!(
            !root.join(safe_id("s1")).exists(),
            "拒绝要发生在落盘之前，不能留下半个证据目录"
        );
    }

    /// 新产物的三样必须齐：请求地址（方法+URL）、抓取时间、字节区间。
    #[test]
    fn a_captured_entry_carries_url_time_and_byte_ranges() {
        let dir = tmp("triple");
        let detail = br#"{"d":1}"#.to_vec();
        let preview = br#"{"p":22}"#.to_vec();
        let index = capture(
            &dir,
            &PairSource {
                detail: detail.clone(),
                preview: preview.clone(),
            },
        );
        let item = &index["items"][0];
        let req = &item["detailRequest"];
        assert_eq!(req["method"], "GET", "方法要照实写");
        assert!(
            req["url"].as_str().unwrap().contains("s1"),
            "地址里要能看出是哪一条：{req}"
        );
        assert!(
            item["fetchedAt"].as_str().is_some_and(|t| t.contains('T')),
            "抓取时间要是 ISO8601，不能是空串"
        );
        let ranges = &item["sealRanges"];
        assert_eq!(
            ranges["detail"],
            serde_json::json!([0, detail.len()]),
            "detail 从 0 开始，覆盖整个文件"
        );
        assert_eq!(
            ranges["preview"][0].as_u64().unwrap() as usize,
            detail.len() + EVIDENCE_SPLIT.len(),
            "preview 紧跟在分隔符之后"
        );
        assert_eq!(
            ranges["preview"][1].as_u64().unwrap() as usize,
            detail.len() + EVIDENCE_SPLIT.len() + preview.len(),
            "preview 的右端 = 封条输入的总长"
        );
        // 复核方拿文件长度重算，必须一致
        let report = verify_index(&dir.join("evidence.json"), &dir.join("evidence")).unwrap();
        assert!(report.passed(), "新产物的区间必须能通过复核");
    }

    /// 哈希对得上、文件长度也对，但索引里的区间被改过——必须点名是区间，
    /// 不能说成「缺文件」。这是「哪一段进了哈希」唯一能被抓住的地方。
    #[test]
    fn tampered_ranges_are_named_not_blurred_into_a_missing_file() {
        let dir = tmp("range-tamper");
        let index = capture(
            &dir,
            &PairSource {
                detail: br#"{"d":1}"#.to_vec(),
                preview: br#"{"p":2}"#.to_vec(),
            },
        );
        let mut tampered = index.clone();
        let end = tampered["items"][0]["sealRanges"]["preview"][1]
            .as_u64()
            .unwrap();
        tampered["items"][0]["sealRanges"]["preview"][1] = serde_json::json!(end + 1);
        fs::write(
            dir.join("evidence.json"),
            serde_json::to_vec(&tampered).unwrap(),
        )
        .unwrap();

        let report = verify_index(&dir.join("evidence.json"), &dir.join("evidence")).unwrap();
        assert_eq!(report.matched, 0);
        let why = report.checks[0].reason.as_deref().unwrap_or("");
        assert!(why.contains("字节区间"), "要指名是区间的问题：{why}");
        assert!(
            !why.contains("缺"),
            "文件都在，说成「缺文件」会让人去补一个并不缺的文件：{why}"
        );
    }

    #[cfg(unix)]
    fn inode(p: &Path) -> u64 {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(p).unwrap().ino()
    }

    /// 同响应只占一份字节：磁盘上一个 inode，两个名字都还在。
    ///
    /// 「两个名字都在」不是随手加的：`proof`、单数据集报告、手动复核命令
    /// 都按名字读，少写一个就得让它们猜「缺的那个是不是去重的结果」。
    #[test]
    fn identical_pair_is_stored_once() {
        let dir = tmp("dedupe");
        let body = br#"{"result":{"data":[["a"],["1"]]}}"#.to_vec();
        let index = capture(
            &dir,
            &PairSource {
                detail: body.clone(),
                preview: body,
            },
        );
        let item = &index["items"][0];
        assert_eq!(
            item["sameBytes"], true,
            "同响应这件事要记进索引，别只在磁盘上体现"
        );
        assert_eq!(
            item["files"].as_array().unwrap().len(),
            2,
            "两个名字都要留着，读者才不用改"
        );
        let folder = dir.join("evidence").join(safe_id("s1"));
        assert!(folder.join("detail.json").is_file());
        assert!(folder.join("preview.json").is_file());
        #[cfg(unix)]
        assert_eq!(
            inode(&folder.join("detail.json")),
            inode(&folder.join("preview.json")),
            "同一份字节只该占一个 inode"
        );
        // 复核口径不变：两个名字照样读得到、哈希照样对得上
        let report = verify_index(&dir.join("evidence.json"), &dir.join("evidence")).unwrap();
        assert!(report.passed(), "去重后原有复核必须仍然通过");
    }

    #[test]
    fn different_pair_keeps_two_copies() {
        let dir = tmp("no-dedupe");
        let index = capture(
            &dir,
            &PairSource {
                detail: br#"{"detail":1}"#.to_vec(),
                preview: br#"{"preview":2}"#.to_vec(),
            },
        );
        assert!(
            index["items"][0].get("sameBytes").is_none(),
            "不同字节时不该写这个字段（false 也省掉，索引不膨胀）"
        );
        let folder = dir.join("evidence").join(safe_id("s1"));
        assert_eq!(
            fs::read(folder.join("detail.json")).unwrap(),
            br#"{"detail":1}"#
        );
        assert_eq!(
            fs::read(folder.join("preview.json")).unwrap(),
            br#"{"preview":2}"#
        );
        #[cfg(unix)]
        assert_ne!(
            inode(&folder.join("detail.json")),
            inode(&folder.join("preview.json"))
        );
    }

    /// 上一轮留下硬链接、这一轮两段字节不同：必须真的写进 preview，
    /// 不能顺着链接把 detail 一起改掉（同一 inode 的两个名字会互相污染）。
    #[test]
    fn recapture_writes_two_real_files_over_an_old_link() {
        let dir = tmp("dedupe-recapture");
        let body = br#"{"same":true}"#.to_vec();
        capture(
            &dir,
            &PairSource {
                detail: body.clone(),
                preview: body,
            },
        );
        capture(
            &dir,
            &PairSource {
                detail: br#"{"detail":true}"#.to_vec(),
                preview: br#"{"preview":true}"#.to_vec(),
            },
        );
        let folder = dir.join("evidence").join(safe_id("s1"));
        assert_eq!(
            fs::read(folder.join("detail.json")).unwrap(),
            br#"{"detail":true}"#,
            "detail 不该被 preview 的内容串味"
        );
        assert_eq!(
            fs::read(folder.join("preview.json")).unwrap(),
            br#"{"preview":true}"#
        );
        let report = verify_index(&dir.join("evidence.json"), &dir.join("evidence")).unwrap();
        assert!(report.passed());
    }

    /// 去重不能让「缺文件」变得无人过问：删掉唯一那份，复核必须红。
    #[test]
    fn deleting_the_only_copy_still_fails_the_check() {
        let dir = tmp("dedupe-missing");
        let body = br#"{"same":true}"#.to_vec();
        capture(
            &dir,
            &PairSource {
                detail: body.clone(),
                preview: body,
            },
        );
        let folder = dir.join("evidence").join(safe_id("s1"));
        fs::remove_file(folder.join("preview.json")).unwrap();
        let report = verify_index(&dir.join("evidence.json"), &dir.join("evidence")).unwrap();
        assert!(!report.passed(), "少了一个名字就必须报不一致");
        assert_eq!(report.matched, 0);
    }
}
