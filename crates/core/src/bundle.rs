//! 发布产物的清单：把「这批产物是哪一版」变成一个可判定的哈希。
//!
//! **为什么需要它**：站点目录里躺着 `data.json` + 1000 份证据 + 500 份报告。
//! 现有门禁只查「引用 → 文件」这一个方向——`verify-evidence` 逐份重算哈希，
//! `verify-reports` 查报告里印的哈希。反方向没人管：多出来的孤儿文件不会被发现，
//! 而「用错 `--out` 补报告」恰好就是往目录里多写文件。这类残留不会报错，
//! 只会让人在半年后数出「500 份报告、512 个文件」时才发现对不上。
//!
//! **做法**（借鉴「制品即代码」）：产物按相对路径列进清单，每项带 `sha256` 与
//! 字节数，再把整张表按路径排序后算一个聚合哈希。于是：
//!
//! - **一个字符串**就能回答「线上这批产物是不是同一个版本」，不需要逐份比对；
//! - 校验是**双向闭包**：清单有、磁盘没有 = 缺失；磁盘有、清单没有 = 孤儿；
//!   两边都有但哈希不同 = 被改过；
//! - **清单自己也被查**：`digest` 与 `entries` 对不上，说明清单被手改过。
//!
//! 这里全是纯函数：扫描目录留给调用方（CLI）。「读盘」不是判定，混进来就
//! 没法用固定输入证明结论了。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// 清单文件名（相对产物根目录）。它不把自己列进自己，否则哈希无法收敛。
pub const FILE: &str = "manifest.json";

/// 清单格式版本。
///
/// 加字段必须递增：旧清单被新代码读到时应当明确拒绝，而不是「少几个字段
/// 也能解析」然后静默放过——那正是配置文件最典型的失效方式。
pub const FORMAT: u32 = 1;

/// 清单里的一条：产物路径 + 内容哈希 + 字节数。
///
/// 字节数不参与聚合哈希（哈希相同则内容必然相同），但它会在校验时单独比对，
/// 用来抓「账本记错了大小」这种不一致——磁盘上 17KB 的文件在清单里写 1KB，
/// 说明清单不是这份文件生成的。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// 相对产物根目录，统一用 `/` 分隔（Windows 上也要一致，否则同一份产物
    /// 在两个平台算出两个聚合哈希）。
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

/// 一次发布对应的产物快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    /// 聚合哈希：`entries` 按路径排序后，逐行 `path\tsha256\n` 再取 sha256。
    pub digest: String,
    /// 已按路径排序。
    pub entries: Vec<Entry>,
}

/// 校验结论。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Check {
    /// 清单声称的聚合哈希。
    pub declared: String,
    /// 按磁盘实际内容算出的聚合哈希。
    pub actual: String,
    /// 清单自洽：格式版本认得、`digest` 与 `entries` 对得上。
    pub manifest_ok: bool,
    /// 清单登记的项数（去重后）。summary 用它，而不是拿哈希长度凑数。
    pub entries: usize,
    /// 清单里有、磁盘上没有。
    pub missing: Vec<String>,
    /// 磁盘上有、清单里没有——孤儿。
    pub extra: Vec<String>,
    /// 两边都有，但哈希或字节数不同。
    pub mismatched: Vec<String>,
    /// 清单里同一路径出现多次。
    pub duplicated: Vec<String>,
}

impl Check {
    /// 全部通过。
    pub fn clean(&self) -> bool {
        self.manifest_ok
            && self.missing.is_empty()
            && self.extra.is_empty()
            && self.mismatched.is_empty()
            && self.duplicated.is_empty()
    }

    /// 给人看的一行结论。终端与 PR 说明都用它，避免两处各写一套措辞。
    pub fn summary(&self) -> String {
        if self.clean() {
            return format!(
                "产物清单一致：{}（登记 {} 项）",
                short(&self.actual),
                self.entries
            );
        }
        let mut parts = Vec::new();
        if !self.manifest_ok {
            parts.push(format!("清单自洽失败（声称 {}）", short(&self.declared)));
        }
        if !self.missing.is_empty() {
            parts.push(format!("缺失 {} 项", self.missing.len()));
        }
        if !self.extra.is_empty() {
            parts.push(format!("孤儿 {} 项", self.extra.len()));
        }
        if !self.mismatched.is_empty() {
            parts.push(format!("被改过 {} 项", self.mismatched.len()));
        }
        if !self.duplicated.is_empty() {
            parts.push(format!("重复登记 {} 项", self.duplicated.len()));
        }
        parts.join("，")
    }
}

/// 取哈希前 12 位，用于打印。完整哈希太长，日志里只看前 12 位足够定位。
fn short(sha: &str) -> &str {
    sha.get(..12).unwrap_or(sha)
}

/// 路径归一：反斜杠转 `/`，去掉开头的 `./` 与 `/`。
///
/// 不归一的话，`./evidence/a.json` 与 `evidence/a.json` 会被当成两条不同产物，
/// 聚合哈希就跟着平台或调用方式变——那等于这个哈希不能用来判断「是不是同一版」。
pub fn normalize_path(path: &str) -> String {
    let mut p = path.replace('\\', "/");
    while let Some(rest) = p.strip_prefix("./") {
        p = rest.to_string();
    }
    p.trim_start_matches('/').to_string()
}

/// 按路径排序后算聚合哈希。与输入顺序无关——这是它能当「快照身份」的前提。
pub fn digest_of(entries: &[Entry]) -> String {
    let mut sorted: Vec<&Entry> = entries.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));

    let mut h = Sha256::new();
    for e in sorted {
        h.update(e.path.as_bytes());
        // 分隔符不能省：`ab` + `c` 与 `a` + `bc` 拼出来是同一串，会撞哈希。
        h.update(b"\t");
        h.update(e.sha256.as_bytes());
        h.update(b"\n");
    }
    crate::evidence::hex(&h.finalize())
}

/// 由路径与内容构造一条登记项。
///
/// 哈希实现只留在这里：CLI 扫描目录时调用它，别的地方再写一遍 `Sha256::digest`
/// 就会在「归一化」这类细节上分叉。
pub fn entry(path: &str, bytes: &[u8]) -> Entry {
    Entry {
        path: normalize_path(path),
        sha256: crate::evidence::hex(&Sha256::digest(bytes)),
        bytes: bytes.len() as u64,
    }
}

/// 由产物列表建清单：归一路径、排序、算聚合哈希。
pub fn build(mut entries: Vec<Entry>) -> Manifest {
    for e in &mut entries {
        e.path = normalize_path(&e.path);
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let digest = digest_of(&entries);
    Manifest {
        format: FORMAT,
        digest,
        entries,
    }
}

/// 清单 vs 磁盘。
pub fn check(manifest: &Manifest, actual: &[Entry]) -> Check {
    let declared_entries: Vec<Entry> = manifest
        .entries
        .iter()
        .map(|e| Entry {
            path: normalize_path(&e.path),
            ..e.clone()
        })
        .collect();

    let declared = digest_of(&declared_entries);
    let actual_digest = digest_of(actual);

    let mut by_path: BTreeMap<&str, &Entry> = BTreeMap::new();
    let mut duplicated = Vec::new();
    for e in &declared_entries {
        if by_path.insert(e.path.as_str(), e).is_some() {
            duplicated.push(e.path.clone());
        }
    }
    duplicated.sort();
    duplicated.dedup();

    let mut on_disk: BTreeMap<&str, &Entry> = BTreeMap::new();
    for e in actual {
        on_disk.insert(e.path.as_str(), e);
    }

    let mut missing = Vec::new();
    let mut mismatched = Vec::new();
    for (path, want) in &by_path {
        match on_disk.get(path) {
            None => missing.push((*path).to_string()),
            Some(got) => {
                if got.sha256 != want.sha256 || got.bytes != want.bytes {
                    mismatched.push((*path).to_string());
                }
            }
        }
    }

    let mut extra: Vec<String> = on_disk
        .keys()
        .filter(|p| !by_path.contains_key(*p))
        .map(|p| (*p).to_string())
        .collect();
    extra.sort();

    Check {
        manifest_ok: manifest.format == FORMAT && declared == manifest.digest,
        entries: by_path.len(),
        declared,
        actual: actual_digest,
        missing,
        extra,
        mismatched,
        duplicated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry_of(path: &str, body: &str) -> Entry {
        entry(path, body.as_bytes())
    }

    fn sample() -> Vec<Entry> {
        vec![
            entry_of("data.json", "{}"),
            entry_of("evidence/a/detail.json", "{\"a\":1}"),
            entry_of("evidence/a/preview.json", "[]"),
            entry_of("reports/a.md", "# a"),
        ]
    }

    #[test]
    fn empty_manifest_is_the_sha_of_nothing() {
        // 空集合也有身份：sha256("") 的十六进制。写成「空串」会让「没有产物」
        // 与「清单读失败」两种状态撞在一起。
        let m = build(Vec::new());
        assert_eq!(
            m.digest,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert!(m.entries.is_empty());
    }

    #[test]
    fn digest_does_not_depend_on_input_order() {
        let a = build(sample());
        let mut reversed = sample();
        reversed.reverse();
        let b = build(reversed);
        assert_eq!(a.digest, b.digest);
        assert_eq!(a.entries, b.entries, "排序后两条清单必须逐项相同");
    }

    #[test]
    fn digest_pins_the_separator_between_fields() {
        // 固定一个手算过的期望值。这条挡的是「把 \t 或 \n 去掉」这类变异——
        // 没有分隔符时不同组合会拼出同一串，聚合哈希就失去区分力。
        let one = build(vec![entry_of("a", "x"), entry_of("b", "y")]);
        let sha_a = crate::evidence::hex(&Sha256::digest(b"x"));
        let sha_b = crate::evidence::hex(&Sha256::digest(b"y"));
        let expect = crate::evidence::hex(&Sha256::digest(
            format!("a\t{sha_a}\nb\t{sha_b}\n").as_bytes(),
        ));
        assert_eq!(one.digest, expect);
    }

    #[test]
    fn one_changed_byte_changes_the_aggregate() {
        let before = build(sample());
        let mut after_entries = sample();
        after_entries[0] = entry_of("data.json", "{\"x\":1}"); // 只改 index 里的内容
        let after = build(after_entries);
        assert_ne!(before.digest, after.digest);
    }

    #[test]
    fn paths_are_normalized_so_platforms_agree() {
        assert_eq!(normalize_path("./evidence/a.json"), "evidence/a.json");
        assert_eq!(normalize_path("evidence\\a.json"), "evidence/a.json");
        assert_eq!(normalize_path("/evidence/a.json"), "evidence/a.json");
        assert_eq!(normalize_path("//evidence//a.json"), "evidence//a.json");

        // 同一份产物用两种写法登记，必须归一成一条，否则聚合哈希会随写法变。
        let a = build(vec![entry_of("./a.json", "x")]);
        let b = build(vec![entry_of("a.json", "x")]);
        assert_eq!(a.digest, b.digest);
    }

    #[test]
    fn check_passes_when_disk_matches_the_manifest() {
        let m = build(sample());
        let c = check(&m, &sample());
        assert!(c.clean(), "{}", c.summary());
        assert_eq!(c.actual, c.declared);
        assert_eq!(c.entries, 4, "登记项数要能报出来");
        // 通过时的那一行必须带上真实哈希与项数：只说「一致」，读者没法引用它。
        let s = c.summary();
        assert!(s.contains(&c.actual[..12]), "{s}");
        assert!(s.contains("登记 4 项"), "{s}");
        assert!(!s.contains("清单自洽失败"), "通过时不该出现失败字样：{s}");
    }

    #[test]
    fn a_missing_file_is_not_reported_as_a_tampered_manifest() {
        let m = build(sample());
        let mut disk = sample();
        disk.pop();
        let c = check(&m, &disk);
        assert!(c.manifest_ok, "清单本身是自洽的");
        let s = c.summary();
        assert!(
            !s.contains("清单自洽失败"),
            "别把「少文件」说成「清单被改」：{s}"
        );
    }

    #[test]
    fn manifest_paths_are_normalized_before_comparison() {
        // 清单可能是 build() 生成的、之后有人把路径写法改花了（加了 `./`）。
        // 写法不该影响结论：比对前归一，否则同一份产物会被判成「缺失 + 孤儿」两条，
        // 报错还说得头头是道。
        let canonical = entry_of("data.json", "{}");
        let m = Manifest {
            format: FORMAT,
            digest: digest_of(std::slice::from_ref(&canonical)),
            entries: vec![Entry {
                path: "./data.json".to_string(),
                ..canonical
            }],
        };
        let c = check(&m, &[entry_of("data.json", "{}")]);
        assert!(c.clean(), "{}", c.summary());
        assert!(c.missing.is_empty() && c.extra.is_empty());
    }

    #[test]
    fn check_names_the_missing_file() {
        let m = build(sample());
        let mut disk = sample();
        disk.retain(|e| e.path != "reports/a.md");
        let c = check(&m, &disk);
        assert!(!c.clean());
        assert_eq!(c.missing, vec!["reports/a.md"]);
        assert!(c.extra.is_empty(), "少一个不该同时报成孤儿");
    }

    #[test]
    fn check_reports_orphan_files() {
        // 这是现有门禁的盲区：多出来的文件没人管，而「用错 --out 补报告」
        // 正好会往目录里多写一批。
        let m = build(sample());
        let mut disk = sample();
        disk.push(entry_of("reports/stale.md", "# 上一批残留"));
        let c = check(&m, &disk);
        assert_eq!(c.extra, vec!["reports/stale.md"]);
        assert!(c.missing.is_empty());
        assert!(!c.clean());
    }

    #[test]
    fn check_sees_a_changed_file_even_when_the_name_is_the_same() {
        let m = build(sample());
        let mut disk = sample();
        disk[0] = entry_of("data.json", "{\"tampered\":true}");
        let c = check(&m, &disk);
        assert_eq!(c.mismatched, vec!["data.json"]);
        assert!(c.missing.is_empty() && c.extra.is_empty());
    }

    #[test]
    fn a_size_only_disagreement_is_still_a_mismatch() {
        // 同一个哈希但字节数对不上，说明清单不是这份文件生成的（例如被手改过）。
        let m = build(sample());
        let mut disk = sample();
        disk[1].bytes += 1;
        let c = check(&m, &disk);
        assert_eq!(c.mismatched, vec!["evidence/a/detail.json"]);
    }

    #[test]
    fn a_hand_edited_manifest_is_not_trusted() {
        let mut m = build(sample());
        // 只删一条、不重算 digest：典型的「手工把报错的项删掉」。
        m.entries.pop();
        let c = check(&m, &sample());
        assert!(!c.manifest_ok, "digest 与 entries 对不上时必须判不可信");
        assert_eq!(
            c.extra,
            vec!["reports/a.md"],
            "被删掉的那条在磁盘上就成了孤儿"
        );
        assert!(!c.clean());
        assert!(c.summary().contains("清单自洽失败"), "{}", c.summary());
    }

    #[test]
    fn an_unknown_format_is_rejected() {
        let mut m = build(sample());
        m.format = FORMAT + 1;
        let c = check(&m, &sample());
        assert!(!c.manifest_ok);
        assert!(!c.clean(), "不认识的格式不能当成通过");
    }

    #[test]
    fn duplicate_registration_is_caught() {
        let mut entries = sample();
        entries.push(entries[0].clone()); // 同一路径登记两次
        let m = build(entries); // build 不去重：重复是调用方的问题，要报出来
        let c = check(&m, &sample());
        assert_eq!(c.duplicated, vec!["data.json"]);
        assert!(!c.clean());
    }

    #[test]
    fn summary_lists_every_problem_kind() {
        let m = build(sample());
        let full = sample();
        // 一个被改、一个原样、一个陌生文件；剩下两条在磁盘上不存在。
        let disk = vec![
            entry_of("data.json", "{\"tampered\":true}"),
            full[1].clone(),
            entry_of("reports/stale.md", "# 残留"),
        ];
        let c = check(&m, &disk);
        let s = c.summary();
        assert!(s.contains("缺失 2 项"), "{s}");
        assert!(s.contains("孤儿 1 项"), "{s}");
        assert!(s.contains("被改过 1 项"), "{s}");
        // 没有问题的类别不许出现「0 项」——那会让读者以为漏查了某一类。
        assert!(!s.contains("重复登记"), "{s}");
        assert!(!s.contains("清单自洽失败"), "{s}");
        assert!(!c.clean());
    }
}
