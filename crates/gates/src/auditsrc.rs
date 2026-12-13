//! 政策调研笔记的凭据门禁：`docs/audit/sources/` 的清单 ↔ 磁盘快照 ↔ 笔记引用三方一致。
//!
//! 迁自 `scripts/check-audit-sources.py`（339 行，D149）。判据、报错文案、错误顺序逐字照搬，
//! 因为它守的东西和 `verify-bundle`（不变量 12）同构：**「没有漏」是唯一价值**，而漏登记的
//! 表现是「一切照常绿」。文案与顺序进了对账基线，改了等于换了尺子。
//!
//! 六类判据（原脚本的编号）：清单有磁盘没有 / 磁盘有清单没有 / 快照被改 / 清单被手改 /
//! 笔记引了没登记的 URL / 豁免理由太短，外加「登记了却没抓」。
//!
//! 真实树基线（迁移前 python 侧实测，两侧逐字对，见 D149）：
//!
//! ```text
//! 政策来源凭据一致：28 条快照 / 17,571,362 字节，digest 92b08e98f38902d7…
//! ```
//!
//! 与 python 的已知差异只有两类，都是「原实现会崩而这里给一句话」：
//!
//! 1. **JSON 读不了的报错文本**。python 打的是 `json.JSONDecodeError` 的原话
//!    （`Expecting property name enclosed in double quotes: line 1 column 12 (char 11)`），
//!    这里打 `json_min` 的话。退出码同为 1，`读不到清单：` 前缀相同。
//! 2. **原实现按 KeyError / TypeError 崩掉的形状**：`entries` 缺 `url`、`fetch` 里混非字符串、
//!    `snapshot` 指向目录。python 抛 traceback（退 1），这里各给一条判据消息（也退 1）。
//!    方向一致（都红），只是这里红得可读。
//!
//! 原脚本的 docstring 写「退出码 2 = 文件读不到 / schema 不认」，实测两条都走 `errs` → 退 1
//! （真实树上缺文件与 schema 不认都打印「政策来源凭据有 N 处不一致」）。本实现照**实测**而非
//! 照注释：2 只留给用法错与模式编不出来。见 D149。
//!
//! 本门禁**不联网**：只核已落盘的东西自洽。抓取要联网，由 `scripts/fetch-audit-sources.py` 负责。
//!
//! 退出码：0 一致 / 1 有不一致 / 2 用法不对或 URL 模式编不出来。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::json_min::{self, group_thousands, Json};
use crate::links::{py_repr, py_repr_list};
use crate::pyscan::{py_read_text, py_strip};
use crate::rxmin::{Flags, Regex};
use crate::strip::sha256_hex;

const REGISTRY_SCHEMA: &str = "assay-audit-sources/v1";
const MANIFEST_SCHEMA: &str = "assay-audit-sources-manifest/v1";

/// 豁免理由的最低长度（去空白后）。参照 `.cargo/mutants.toml` 的 EXCLUDED 做法：
/// 理由太短等于没有理由，「不需要」三个字能豁免任何东西。
const MIN_REASON_LEN: usize = 20;

/// 笔记里抓 URL 的模式。字符类里同时有 `"` 和 `'`，还有反引号——所以整条是个 raw string。
///
/// 类里没有全角标点：`，` 与 `）` 会被**吞进 URL**（真实树上 `docs/audit/*.md` 的写法是
/// 「来源 https://x.html）」这类半角括号收尾，全角的那条本来就登记错了）。这条是判据本体，
/// 25 棵变异树里专门有一棵钉它。
///
/// 写法本身也是个坑：`r#"…"#` 的终止符是**第一处** `"#`，尾部多打一个 `"` 不会报错，
/// 只会把模式变成「URL 后面必须跟一个引号」并把那个引号吃进结果——所有不带引号收尾的
/// URL 反而一个也抽不到。真值由 `url_pattern_matches_python_set` 逐字符钉住。
const URL_PATTERN: &str = r#"https?://[^\s)>\]"'`]+"#;

// ── JSON 取值的最小件 ─────────────────────────────────────────────────────

/// python 的 `repr(v)`，v 是从 JSON 来的任意值。
///
/// 为什么要整段而不是只处理字符串：`{reg.get('schema')!r}` 打的是 `42` 而不是 `'42'`，
/// 而 schema 写错成数字是「清单被手改」最常见的形状。缺键与 `null` 在 python 里都是 `None`。
fn py_repr_json(v: Option<&Json>) -> String {
    match v {
        Some(Json::Str(s)) => py_repr(s),
        Some(Json::Array(items)) => {
            let body: Vec<String> = items.iter().map(|x| py_repr_json(Some(x))).collect();
            format!("[{}]", body.join(", "))
        }
        Some(Json::Object(entries)) => {
            let body: Vec<String> = entries
                .iter()
                .map(|(k, x)| format!("{}: {}", py_repr(k), py_repr_json(Some(x))))
                .collect();
            format!("{{{}}}", body.join(", "))
        }
        // Null / Bool / Int / Float：`repr` 与 `str` 同形，直接走 json_min 的那份。
        other => other
            .map(|x| x.py_str())
            .transpose()
            .unwrap_or(Some("None".to_string()))
            .unwrap_or_else(|| "None".to_string()),
    }
}

/// python 的 `str(v)`：字符串不带引号，其余同 `repr`。f-string 里不带 `!r` 的那些走这条。
fn py_str_json(v: Option<&Json>) -> String {
    match v {
        Some(Json::Str(s)) => s.clone(),
        other => py_repr_json(other),
    }
}

/// `v or default`，只认字符串：缺键 / `null` / 空串都算假，走 default。
///
/// 真值而非字符串的项（`"match": 5`）在 python 会带着 `5` 继续跑，下一句 `startswith` 抛
/// TypeError；这里退回 default，后果同为「红」，只是红得可读。见模块头差异 2。
fn or_str<'a>(v: Option<&'a Json>, default: &'a str) -> &'a str {
    match v {
        Some(Json::Str(s)) if !s.is_empty() => s,
        _ => default,
    }
}

/// `e.get(key, default)` 的字符串读法（非字符串项退回 default，理由同 [`or_str`]）。
fn get_str<'a>(v: &'a Json, key: &str, default: &'a str) -> &'a str {
    match v.get(key) {
        Some(Json::Str(s)) => s,
        _ => default,
    }
}

/// `reg.get("fetch") or []`：拆成字符串表，附带给出一批判据消息。
///
/// 消息顺序照 python：先「fetch 是空的」（假值一律算空，含 `false` / `0` / `""` / `{}`，
/// 因为 python 那句是 `or []`），再逐项检查。
///
/// 后两类是原实现不会说出口的形状：混进非字符串时 python 带着它继续跑（`5` 最后冒出一条
/// 「登记了但没抓：5」，`{"u": ...}` 直接 TypeError 崩在 `{u for u in fetch ...}`），非列表
/// 时 `.count()` 抛 AttributeError。这里各给一句——不是修 bug，是把「静默走偏」改成当场红。
/// 见模块头差异 2。
fn fetch_list(reg: &Json) -> (Vec<String>, Vec<String>) {
    let raw = reg.get("fetch");
    if !truthy(raw) {
        return (Vec::new(), vec!["registry 的 fetch 是空的".to_string()]);
    }
    let items = match raw {
        Some(Json::Array(items)) => items,
        Some(other) => {
            return (
                Vec::new(),
                vec![format!("registry 的 fetch 不是列表：{}", other.type_name())],
            );
        }
        None => unreachable!("假值已在上面拦下"),
    };
    let mut out = Vec::with_capacity(items.len());
    let mut notes = Vec::new();
    for it in items {
        match it {
            Json::Str(s) => out.push(s.clone()),
            other => notes.push(format!(
                "registry 的 fetch 有非字符串项：{}",
                py_repr_json(Some(other))
            )),
        }
    }
    (out, notes)
}

/// `obj.get(key) or []` 的通用读法：假值退回空表且不吭声（与 python 同），真值又不是列表时
/// python 会崩在下标或 `str.get()` 上，这里报一句类型。理由同 [`fetch_list`]。
fn py_or_list<'a>(raw: Option<&'a Json>, label: &str, errs: &mut Vec<String>) -> Vec<&'a Json> {
    if !truthy(raw) {
        return Vec::new();
    }
    match raw {
        Some(Json::Array(items)) => items.iter().collect(),
        Some(other) => {
            errs.push(format!("{label} 不是列表：{}", other.type_name()));
            Vec::new()
        }
        None => Vec::new(),
    }
}

fn load(path: &Path) -> Result<Json, String> {
    let text = py_read_text(path).map_err(|e| format!("{}：{e}", path.display()))?;
    json_min::parse(&text).map_err(|e| format!("{}：{e}", path.display()))
}

// ── 聚合摘要 ──────────────────────────────────────────────────────────────

/// 与 `scripts/fetch-audit-sources.py` 逐字相同的算法：按 url 排序，链式喂 `url\n sha\n bytes\n`。
///
/// 两份实现是有意的（原脚本的 docstring 就这么写）：门禁不能 import 抓取脚本，那会把联网逻辑
/// 拖进 `just check`；而口径必须一致。改算法时两边都要改，且 `--selftest` 的「清单被手改」
/// 那条会当场红。
fn aggregate_digest(entries: &[Json]) -> String {
    let mut lines: Vec<(String, String)> = Vec::with_capacity(entries.len());
    for e in entries {
        let url = get_str(e, "url", "");
        let sha = py_str_json(e.get("sha256"));
        let bytes = py_str_json(e.get("bytes"));
        lines.push((url.to_string(), format!("{url}\n{sha}\n{bytes}\n")));
    }
    // python 的 `sorted(key=...)` 是稳定排序：同 url 时保持书写顺序。`sort_by` 也稳定。
    lines.sort_by(|a, b| a.0.cmp(&b.0));
    let joined: String = lines.iter().map(|(_, line)| line.as_str()).collect();
    sha256_hex(joined.as_bytes())
}

// ── 笔记里的 URL ──────────────────────────────────────────────────────────

/// 笔记里出现的每个 URL → 引用它的笔记文件名（保序，重复出现就重复登记）。
///
/// 只扫 `docs/audit/*.md`：不递归（`sources/` 下的 json 不是笔记），也不认隐藏文件
/// ——这两条都是 python `Path.glob("*.md")` 的行为，写成 `rglob` 会把凭据目录自己扫进去。
fn note_urls(
    audit_dir: &Path,
    url_re: &Regex,
    errs: &mut Vec<String>,
) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut names: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(audit_dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".md") || name.starts_with('.') {
                continue;
            }
            if entry.path().is_file() {
                names.push(name);
            }
        }
    }
    names.sort();
    for name in names {
        let text = match py_read_text(&audit_dir.join(&name)) {
            Ok(t) => t,
            Err(e) => {
                errs.push(format!("读不了笔记 {name}：{e}"));
                continue;
            }
        };
        let chs: Vec<char> = text.chars().collect();
        for m in url_re.find_all(&chs) {
            let url: String = chs[m.start..m.end].iter().collect();
            out.entry(url).or_default().push(name.clone());
        }
    }
    out
}

// ── 判定主体 ──────────────────────────────────────────────────────────────

/// 返回问题列表；空 = 一致。路径参数化是为了 `--selftest` 能造坏样本树。
pub(crate) fn check(src_dir: &Path, audit_dir: &Path, url_re: &Regex) -> Vec<String> {
    let mut errs: Vec<String> = Vec::new();
    let registry = src_dir.join("registry.json");
    let manifest_path = src_dir.join("manifest.json");
    let snapshots = src_dir.join("snapshots");

    if !registry.exists() {
        return vec![format!("缺 {}", registry.display())];
    }
    if !manifest_path.exists() {
        return vec![format!(
            "缺 {}（跑 python3 scripts/fetch-audit-sources.py）",
            manifest_path.display()
        )];
    }

    let (reg, man) = match (load(&registry), load(&manifest_path)) {
        (Ok(r), Ok(m)) => (r, m),
        (Err(e), _) | (_, Err(e)) => return vec![format!("读不到清单：{e}")],
    };

    if !is_schema(&reg, REGISTRY_SCHEMA) {
        // python：`reg.get("schema") != REGISTRY_SCHEMA`，缺键也算不认。
        errs.push(format!(
            "registry schema 不是 {REGISTRY_SCHEMA}：{}",
            py_repr_json(reg.get("schema"))
        ));
    }
    if !is_schema(&man, MANIFEST_SCHEMA) {
        errs.push(format!(
            "manifest schema 不是 {MANIFEST_SCHEMA}：{}",
            py_repr_json(man.get("schema"))
        ));
    }

    // —— 登记表本身 ——
    let (fetch, fetch_notes) = fetch_list(&reg);
    errs.extend(fetch_notes);
    let dupes: BTreeSet<&str> = fetch
        .iter()
        .filter(|u| fetch.iter().filter(|x| x == u).count() > 1)
        .map(String::as_str)
        .collect();
    if !dupes.is_empty() {
        let list: Vec<String> = dupes.into_iter().map(str::to_string).collect();
        errs.push(format!("registry 的 fetch 有重复：{}", py_repr_list(&list)));
    }
    let exempt = py_or_list(reg.get("exempt"), "registry 的 exempt", &mut errs);
    for ex in &exempt {
        let reason = py_strip(or_str(ex.get("reason"), "")).to_string();
        // 字数按码点：python 的 `len(str)`。真实树上的理由满是中文，按字节会大一截。
        if reason.replace(' ', "").chars().count() < MIN_REASON_LEN {
            errs.push(format!(
                "豁免 {} 的理由太短（{} 字，下限 {MIN_REASON_LEN}）",
                py_repr_json(ex.get("match")),
                reason.chars().count()
            ));
        }
        if !truthy(ex.get("match")) {
            errs.push("有豁免条目没有 match".to_string());
        }
    }

    // —— 笔记引用的 URL 都要有交代 ——
    for (url, notes) in note_urls(audit_dir, url_re, &mut errs) {
        if fetch.iter().any(|f| f == &url) {
            continue;
        }
        if exempt.iter().any(|ex| {
            let prefix = or_str(ex.get("match"), "\u{0}");
            url.starts_with(prefix)
        }) {
            continue;
        }
        let cited: Vec<String> = notes
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        errs.push(format!(
            "笔记引用的 URL 既没登记也没豁免：{url}\n\
             \x20   引用它的笔记：{}\n\
             \x20   要么加进 registry.json 的 fetch，要么加一条 exempt 并写清理由。",
            cited.join(", ")
        ));
    }

    // —— 清单 ↔ 磁盘 ——
    let entries = py_or_list(man.get("entries"), "manifest 的 entries", &mut errs);
    let mut by_url: BTreeSet<String> = BTreeSet::new();
    let mut urlless = 0usize;
    for e in &entries {
        match e.get("url") {
            Some(Json::Str(u)) => {
                if !by_url.insert(u.clone()) {
                    errs.push("manifest 的 entries 里有重复 url".to_string());
                }
            }
            _ => urlless += 1,
        }
    }
    if urlless > 0 {
        errs.push(format!("manifest 的 entries 里有 {urlless} 项没有 url"));
    }

    for e in &entries {
        let url = get_str(e, "url", "?");
        if !fetch.iter().any(|f| f == url) {
            errs.push(format!("manifest 里有 registry 没登记的 URL：{url}"));
        }
        // 报错里打的是 `e.get('snapshot')` 原值（缺键打 None），路径变量那个 `or ""` 只用来定位。
        let snap_name = py_str_json(e.get("snapshot"));
        let snap = src_dir.join(or_str(e.get("snapshot"), ""));
        if !snap.exists() {
            errs.push(format!("清单有、磁盘没有（缺失）：{snap_name} ← {url}"));
            continue;
        }
        let data = match std::fs::read(&snap) {
            Ok(d) => d,
            Err(e2) => {
                errs.push(format!("读不了快照 {}：{e2}", snap.display()));
                continue;
            }
        };
        let listed_bytes = e.get("bytes").and_then(|v| v.to_py_int().ok());
        if listed_bytes != Some(data.len() as i64) {
            errs.push(format!(
                "字节数对不上：{snap_name} 磁盘 {} / 清单 {}",
                data.len(),
                py_str_json(e.get("bytes"))
            ));
        }
        let got = sha256_hex(&data);
        let want_sha = match e.get("sha256") {
            Some(Json::Str(s)) => Some(s.as_str()),
            _ => None,
        };
        if Some(got.as_str()) != want_sha {
            errs.push(format!(
                "哈希对不上（被改）：{snap_name}\n\
                 \x20   磁盘 {got}\n\
                 \x20   清单 {}",
                py_str_json(e.get("sha256"))
            ));
        }
    }

    let listed: BTreeSet<PathBuf> = entries
        .iter()
        .map(|e| resolve_loose(&src_dir.join(or_str(e.get("snapshot"), ""))))
        .collect();
    if snapshots.is_dir() {
        let mut files: Vec<PathBuf> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&snapshots) {
            for entry in rd.flatten() {
                files.push(entry.path());
            }
        }
        files.sort();
        for f in files {
            if !listed.contains(&resolve_loose(&f)) {
                let name = f
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                errs.push(format!("磁盘有、清单没有（孤儿）：snapshots/{name}"));
            }
        }
    }

    // —— 登记了却没抓 ——
    for url in &fetch {
        if !by_url.contains(url.as_str()) {
            errs.push(format!("registry 登记了但 manifest 里没有（没抓）：{url}"));
        }
    }

    // —— 清单被手改 ——
    let owned: Vec<Json> = entries.into_iter().cloned().collect();
    let want = aggregate_digest(&owned);
    let listed_digest = match man.get("digest") {
        Some(Json::Str(s)) => Some(s.as_str()),
        _ => None,
    };
    if listed_digest != Some(want.as_str()) {
        errs.push(format!(
            "digest 与 entries 对不上（清单被手改）：清单 {} / 实算 {want}",
            py_str_json(man.get("digest"))
        ));
    }

    errs
}

/// `v.get("schema") == want`：缺键与 `null` 都算不认（python 的 `!=` 直接比对象）。
fn is_schema(v: &Json, want: &str) -> bool {
    matches!(v.get("schema"), Some(Json::Str(s)) if s == want)
}

/// `Path.resolve()` 的不严格版本：路径不存在时也要给出可比对的形态。
///
/// python 的 `resolve()` 默认不要求存在，而 `canonicalize()` 要求。「清单有磁盘没有」这一类
/// 正是要比对**不存在**的路径，所以先做一轮词法消解（`.` / `..`），再拿最深的存在祖先
/// 归一，余下的组件原样接上。真实树的 snapshots/ 里没有软链，这条与 `resolve()` 逐字同形。
fn resolve_loose(path: &Path) -> PathBuf {
    // 第一趟：词法消解。不能拿 `Path::file_name()` 逐段回退——`a/../b` 那一段的
    // file_name 是 None，回退到它就直接断了，`..` 会被原样留在比对键里。
    let mut lex: Vec<std::path::Component<'_>> = Vec::new();
    for c in path.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => match lex.last() {
                // 只吃掉普通段：根与已有的 `..` 都不动，`/a/../../b` 落在根而不是跑到根上面。
                Some(std::path::Component::Normal(_)) => {
                    lex.pop();
                }
                _ => lex.push(c),
            },
            other => lex.push(other),
        }
    }
    // 第二趟：最深的存在前缀走 canonicalize（连软链一起解开），剩下的原样接上。
    let join = |parts: &[std::path::Component<'_>]| -> PathBuf {
        parts.iter().map(|c| c.as_os_str()).collect()
    };
    let mut split = lex.len();
    while split > 0 && !join(&lex[..split]).exists() {
        split -= 1;
    }
    let head = join(&lex[..split]);
    let mut out = head.canonicalize().unwrap_or(head);
    for name in &lex[split..] {
        out.push(name.as_os_str());
    }
    out
}

/// python 的真值判断，只用在这几处 `or` / `if not` 上。
fn truthy(v: Option<&Json>) -> bool {
    match v {
        None | Some(Json::Null) => false,
        Some(Json::Bool(b)) => *b,
        Some(Json::Int(n)) => *n != 0,
        Some(Json::Float(f)) => *f != 0.0,
        Some(Json::Str(s)) => !s.is_empty(),
        Some(Json::Array(items)) => !items.is_empty(),
        Some(Json::Object(entries)) => !entries.is_empty(),
    }
}

// ── 自测：造坏样本，断言每一类都抓得住 ──────────────────────────────────────

/// 干净样本的 URL 与内容。`sha256(b"hello")`，与 python 侧 `--selftest` 同一份底本。
const GOOD_URL: &str = "https://example.gov.cn/a.html";
const GOOD_SNAP: &[u8] = b"hello";
const GOOD_SNAP_SHA: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

/// 一份样本树的四处可破坏点：登记表、清单、快照字节、笔记。
struct Sample {
    reg: String,
    man: String,
    snap: Vec<u8>,
    note: String,
    drop_snap: bool,
    extra: Vec<(String, Vec<u8>)>,
}

/// 干净底本。逐字照 python 的 `good_reg` / `good_man`，连豁免理由那句一起——
/// 那句去掉空格后正好 20 字，卡在 `MIN_REASON_LEN` 的下沿，改一个字自测就红。
fn good_entries() -> String {
    format!(
        "[{{\"url\": \"{GOOD_URL}\", \"snapshot\": \"snapshots/x.html\", \"status\": 200, \
         \"contentType\": \"text/html\", \"bytes\": 5, \"sha256\": \"{GOOD_SNAP_SHA}\"}}]"
    )
}

/// 现算 digest：抄常量等于把「算法改了会不会红」从自测里删掉。
fn digest_of(entries_json: &str) -> String {
    match json_min::parse(entries_json) {
        Ok(Json::Array(items)) => aggregate_digest(&items),
        _ => String::new(),
    }
}

fn good_manifest() -> String {
    let entries = good_entries();
    let digest = digest_of(&entries);
    format!(
        "{{\"schema\": \"{MANIFEST_SCHEMA}\", \"entries\": {entries}, \"digest\": \"{digest}\"}}"
    )
}

fn good_registry() -> String {
    format!(
        "{{\"schema\": \"{REGISTRY_SCHEMA}\", \"fetch\": [\"{GOOD_URL}\"], \"exempt\": \
         [{{\"match\": \"https://example.org/\", \"reason\": \"这是 selftest 造的豁免理由，够长。\"}}]}}"
    )
}

impl Sample {
    fn good() -> Self {
        Self {
            reg: good_registry(),
            man: good_manifest(),
            snap: GOOD_SNAP.to_vec(),
            note: format!("见 {GOOD_URL}\n"),
            drop_snap: false,
            extra: Vec::new(),
        }
    }

    /// 落盘并返回 (sources 目录, 笔记目录)。参数化路径正是 `check()` 收两个目录的原因。
    fn write(&self, dir: &crate::TempDir) -> (PathBuf, PathBuf) {
        let audit = dir.join("docs/audit");
        let src = audit.join("sources");
        std::fs::create_dir_all(src.join("snapshots")).expect("建快照目录应成功");
        std::fs::write(src.join("registry.json"), &self.reg).expect("写登记表应成功");
        std::fs::write(src.join("manifest.json"), &self.man).expect("写清单应成功");
        if !self.drop_snap {
            std::fs::write(src.join("snapshots/x.html"), &self.snap).expect("写快照应成功");
        }
        for (name, bytes) in &self.extra {
            std::fs::write(src.join("snapshots").join(name), bytes).expect("写额外快照应成功");
        }
        std::fs::write(audit.join("n.md"), &self.note).expect("写笔记应成功");
        (src, audit)
    }
}

/// 一条自测样本：拿正则跑一次 `check`，把错误列表交回判定。正则走参数而不是捕获，
/// 这样别名不需要生命周期，`Vec` 的协变问题也不会出现。
type Case = Box<dyn Fn(&Regex) -> Vec<String>>;

pub(crate) fn selftest(url_re: &Regex) -> u8 {
    let mut cases: Vec<(String, Case)> = Vec::new();
    let mut add = |name: &str, f: Case| cases.push((name.to_string(), f));

    add(
        "干净样本必须通过",
        Box::new(|url_re: &Regex| {
            let dir = crate::TempDir::new("audit-clean");
            let (src, audit) = Sample::good().write(&dir);
            check(&src, &audit, url_re)
        }),
    );

    add(
        "清单有磁盘没有（缺失）",
        Box::new(|url_re: &Regex| {
            let dir = crate::TempDir::new("audit-missing");
            let mut s = Sample::good();
            s.drop_snap = true;
            let (src, audit) = s.write(&dir);
            check(&src, &audit, url_re)
        }),
    );

    add(
        "磁盘有清单没有（孤儿）",
        Box::new(|url_re: &Regex| {
            let dir = crate::TempDir::new("audit-orphan");
            let mut s = Sample::good();
            s.extra.push(("y.html".to_string(), b"orphan".to_vec()));
            let (src, audit) = s.write(&dir);
            check(&src, &audit, url_re)
        }),
    );

    add(
        "快照被改（哈希对不上）",
        Box::new(|url_re: &Regex| {
            let dir = crate::TempDir::new("audit-tampered");
            let mut s = Sample::good();
            s.snap = b"world".to_vec();
            let (src, audit) = s.write(&dir);
            check(&src, &audit, url_re)
        }),
    );

    add(
        "清单被手改（digest 对不上）",
        Box::new(|url_re: &Regex| {
            let dir = crate::TempDir::new("audit-edited");
            let mut s = Sample::good();
            // bytes 改成 6 而 digest 仍是旧 entries 算的：两条同时红，顺序也钉住。
            s.man = format!(
                "{{\"schema\": \"{MANIFEST_SCHEMA}\", \"entries\": \
                 [{{\"url\": \"{GOOD_URL}\", \"snapshot\": \"snapshots/x.html\", \"status\": 200, \
                 \"contentType\": \"text/html\", \"bytes\": 6, \"sha256\": \"{GOOD_SNAP_SHA}\"}}], \
                 \"digest\": \"{}\"}}",
                digest_of(&good_entries())
            );
            let (src, audit) = s.write(&dir);
            check(&src, &audit, url_re)
        }),
    );

    add(
        "笔记引了没登记的 URL",
        Box::new(|url_re: &Regex| {
            let dir = crate::TempDir::new("audit-unregistered");
            let mut s = Sample::good();
            s.note = "见 https://new.gov.cn/b.html\n".to_string();
            let (src, audit) = s.write(&dir);
            check(&src, &audit, url_re)
        }),
    );

    add(
        "豁免理由太短",
        Box::new(|url_re: &Regex| {
            let dir = crate::TempDir::new("audit-short-reason");
            let mut s = Sample::good();
            s.reg = format!(
                "{{\"schema\": \"{REGISTRY_SCHEMA}\", \"fetch\": [\"{GOOD_URL}\"], \"exempt\": \
                 [{{\"match\": \"https://example.org/\", \"reason\": \"不需要\"}}]}}"
            );
            let (src, audit) = s.write(&dir);
            check(&src, &audit, url_re)
        }),
    );

    add(
        "登记了但没抓",
        Box::new(|url_re: &Regex| {
            let dir = crate::TempDir::new("audit-not-fetched");
            let mut s = Sample::good();
            s.reg = format!(
                "{{\"schema\": \"{REGISTRY_SCHEMA}\", \
                 \"fetch\": [\"{GOOD_URL}\", \"https://example.gov.cn/b.html\"], \"exempt\": \
                 [{{\"match\": \"https://example.org/\", \"reason\": \"这是 selftest 造的豁免理由，够长。\"}}]}}"
            );
            let (src, audit) = s.write(&dir);
            check(&src, &audit, url_re)
        }),
    );

    let mut bad = 0usize;
    for (name, f) in &cases {
        let errs = f(url_re);
        let (ok, detail) = if name.starts_with("干净") {
            let ok = errs.is_empty();
            let detail = if ok {
                "无问题".to_string()
            } else {
                let head: Vec<String> = errs.iter().take(1).cloned().collect();
                format!("竟然报了 {} 条：{}", errs.len(), py_repr_list(&head))
            };
            (ok, detail)
        } else {
            let ok = !errs.is_empty();
            let detail = if ok {
                let first_line = errs[0].split('\n').next().unwrap_or("").to_string();
                format!("抓到 {} 条：{first_line}", errs.len())
            } else {
                "没抓到".to_string()
            };
            (ok, detail)
        };
        println!("  {} {name} —— {detail}", if ok { "✓" } else { "✗" });
        if !ok {
            bad += 1;
        }
    }

    println!(
        "\nselftest：{}/{len} 通过",
        cases.len() - bad,
        len = cases.len()
    );
    if bad > 0 {
        1
    } else {
        0
    }
}

// ── 入口 ─────────────────────────────────────────────────────────────────

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{err}\n  assay-gates check-audit-sources [--root <仓库根>] [--selftest]");
            return 2;
        }
    };
    let url_re = match Regex::compile(URL_PATTERN, Flags::PLAIN) {
        Ok(r) => r,
        Err(e) => {
            // 模式编不出来是「门禁看不懂自己的判据」，不是「笔记里没有 URL」。
            eprintln!("{e}");
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest(&url_re);
    }
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    // python 的 ROOT 来自 `Path(__file__).resolve()`，本就是归一过的绝对路径；
    // 报错文案里带的是它，不归一就会打出 `./docs/...` 这种两侧不同的形状。
    let root = root.canonicalize().unwrap_or(root);
    let audit_dir = root.join("docs").join("audit");
    let src_dir = audit_dir.join("sources");

    let errs = check(&src_dir, &audit_dir, &url_re);
    if !errs.is_empty() {
        println!("政策来源凭据有 {} 处不一致：\n", errs.len());
        for e in &errs {
            println!("  ✗ {e}");
        }
        return 1;
    }

    // 与 python 一样再读一次清单：成功行要的是 entries 的条数、总字节与 digest，
    // 从 `check()` 里往外传会把它变成「顺带返回一堆中间量」的第二种形状。
    let man = match load(&src_dir.join("manifest.json")) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("读不到清单：{e}");
            return 2;
        }
    };
    let entries: Vec<&Json> = match man.get("entries") {
        Some(Json::Array(items)) => items.iter().collect(),
        other => {
            eprintln!(
                "entries 不是列表（{}）",
                other.map(Json::type_name).unwrap_or("NoneType")
            );
            return 2;
        }
    };
    let mut total = 0i64;
    for e in &entries {
        match e.get("bytes") {
            Some(v) if v.to_py_int().is_ok() => total += v.to_py_int().unwrap_or(0),
            Some(v) => {
                eprintln!("bytes 不是整数：{}", py_repr_json(Some(v)));
                return 2;
            }
            None => {
                eprintln!("entries 里有项缺 bytes");
                return 2;
            }
        }
    }
    let digest = match man.get("digest") {
        Some(Json::Str(s)) => s.chars().take(16).collect::<String>(),
        _ => String::new(),
    };
    println!(
        "政策来源凭据一致：{} 条快照 / {} 字节，digest {digest}…",
        entries.len(),
        group_thousands(total)
    );
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("gates 应在 crates/ 下")
            .to_path_buf()
    }

    fn url_re() -> Regex {
        Regex::compile(URL_PATTERN, Flags::PLAIN).expect("URL 模式必须编得出来")
    }

    /// 抓 URL：把模式里那七个排除字符逐个钉住，外加「全角标点不算分隔」这条判据本体。
    /// 真值取自 python `re.findall` 实测（对账基线见 D149）。
    #[test]
    fn url_pattern_matches_python_set() {
        let re = url_re();
        let grab = |text: &str| -> Vec<String> {
            let chs: Vec<char> = text.chars().collect();
            re.find_all(&chs)
                .into_iter()
                .map(|m| chs[m.start..m.end].iter().collect())
                .collect()
        };
        assert_eq!(
            grab("来源 https://a.gov.cn/one.html）中文括号"),
            vec!["https://a.gov.cn/one.html）中文括号".to_string()],
            "全角括号与中文都被吞进 URL——这条是判据本体，不是 bug"
        );
        assert_eq!(
            grab("来源 https://a.gov.cn/one.html，后面是中文"),
            vec!["https://a.gov.cn/one.html，后面是中文".to_string()]
        );
        for stop in [')', '>', ']', '"', '\'', '`', ' ', '\n', '\t'] {
            assert_eq!(
                grab(&format!("https://a.gov.cn/x.html{stop}尾巴")),
                vec!["https://a.gov.cn/x.html".to_string()],
                "`{stop}` 必须终止匹配"
            );
        }
        // `http` 也行（`https?`），但 `htp` 不行；query 串里的 `?` `&` `=` 都在 URL 内。
        assert_eq!(
            grab("http://a.cn/p?a=1&b=2"),
            vec!["http://a.cn/p?a=1&b=2".to_string()]
        );
        assert_eq!(grab("htp://a.cn"), Vec::<String>::new());
        // 反引号包裹的写法：行首那个反引号不是 URL 的一部分。
        assert_eq!(
            grab("`https://a.gov.cn/four.html`"),
            vec!["https://a.gov.cn/four.html".to_string()]
        );
    }

    #[test]
    fn aggregate_digest_matches_measured_python() {
        // 干净样本的 digest，python 侧实测（也是真实树之外唯一一份可复算的样本）。
        assert_eq!(
            digest_of(&good_entries()),
            "d71de8dcadf0ebf96ed2b7710cf29d181b59f23b9a68d65d59fa2a8740a3bc8c"
        );
    }

    /// 真实树必须判绿：`--selftest` 的样本底本就是它，红了说明底本变了。
    #[test]
    fn real_tree_is_consistent() {
        let root = repo_root();
        let audit = root.join("docs").join("audit");
        let src = audit.join("sources");
        let errs = check(&src, &audit, &url_re());
        assert_eq!(errs, Vec::<String>::new(), "真实树应当零命中：{errs:?}");
    }

    /// 真实树的三个数字钉在一起：条数 / 总字节 / digest 前缀。换批次时这条会红，
    /// 那是**提醒去刷新文档**，不是门禁坏了（同 D101 的基准日立场）。
    #[test]
    fn real_tree_baseline_is_the_measured_one() {
        let root = repo_root();
        let src = root.join("docs").join("audit").join("sources");
        let man = load(&src.join("manifest.json")).expect("真实树清单应当读得懂");
        let items = match man.get("entries") {
            Some(Json::Array(v)) => v,
            _ => panic!("真实树 entries 应为列表"),
        };
        let total: i64 = items
            .iter()
            .map(|e| e.get("bytes").unwrap().to_py_int().unwrap())
            .sum();
        assert_eq!(items.len(), 28);
        assert_eq!(total, 17_571_362);
        assert_eq!(group_thousands(total), "17,571,362");
        let digest = match man.get("digest") {
            Some(Json::Str(s)) => s.clone(),
            _ => panic!("真实树 digest 应为字符串"),
        };
        assert_eq!(&digest[..16], "92b08e98f38902d7");
        assert_eq!(digest, aggregate_digest(items));
    }

    /// 每类破坏都要抓到，且**首条消息逐字**是 python 那句话。真实树零命中不算通过。
    #[test]
    fn every_degradation_is_caught_with_the_python_text() {
        let re = url_re();
        let run = |s: Sample| {
            let dir = crate::TempDir::new("audit-case");
            let (src, audit) = s.write(&dir);
            check(&src, &audit, &re)
        };
        let first = |errs: Vec<String>| errs.first().cloned().unwrap_or_default();

        let mut drop = Sample::good();
        drop.drop_snap = true;
        assert_eq!(
            first(run(drop)),
            format!("清单有、磁盘没有（缺失）：snapshots/x.html ← {GOOD_URL}")
        );

        let mut orphan = Sample::good();
        orphan.extra.push(("y.html".into(), b"orphan".to_vec()));
        assert_eq!(
            first(run(orphan)),
            "磁盘有、清单没有（孤儿）：snapshots/y.html"
        );

        let mut tampered = Sample::good();
        tampered.snap = b"world".to_vec();
        let errs = run(tampered);
        assert_eq!(
            first(errs.clone()),
            format!(
                "哈希对不上（被改）：snapshots/x.html\n    磁盘 {}\n    清单 {GOOD_SNAP_SHA}",
                sha256_hex(b"world")
            )
        );
        assert_eq!(errs.len(), 1, "只改内容不该连带报字节数");

        let mut longer = Sample::good();
        longer.snap = b"hello world".to_vec();
        let errs = run(longer);
        assert_eq!(
            errs[0], "字节数对不上：snapshots/x.html 磁盘 11 / 清单 5",
            "字节数那条要先于哈希那条"
        );
        assert_eq!(errs.len(), 2);

        let mut short = Sample::good();
        short.reg = format!(
            "{{\"schema\": \"{REGISTRY_SCHEMA}\", \"fetch\": [\"{GOOD_URL}\"], \
             \"exempt\": [{{\"match\": \"https://带中文/它's \\\"q\\\"\", \"reason\": \"短\"}}]}}"
        );
        short.note = "见 https://带中文/它's 的一页\n".to_string();
        let errs = run(short);
        assert_eq!(
            first(errs.clone()),
            "豁免 'https://带中文/它\\'s \"q\"' 的理由太短（1 字，下限 20）",
            "repr 的引号选择与转义都在报错文案里"
        );
        // 那条豁免没有命中笔记里的 URL（前缀不同），所以还多一条未登记。
        assert_eq!(errs.len(), 2);

        let mut dup = Sample::good();
        dup.reg = format!(
            "{{\"schema\": \"{REGISTRY_SCHEMA}\", \"fetch\": [\"{GOOD_URL}\", \"{GOOD_URL}\"], \
             \"exempt\": []}}"
        );
        assert_eq!(
            first(run(dup)),
            format!("registry 的 fetch 有重复：['{GOOD_URL}']")
        );

        let mut no_schema = Sample::good();
        no_schema.reg = format!("{{\"fetch\": [\"{GOOD_URL}\"], \"exempt\": []}}");
        assert_eq!(
            first(run(no_schema)),
            format!("registry schema 不是 {REGISTRY_SCHEMA}：None")
        );
    }

    #[test]
    fn schema_written_as_number_is_reprd_without_quotes() {
        let re = url_re();
        let dir = crate::TempDir::new("audit-schema-int");
        let mut s = Sample::good();
        s.man = format!(
            "{{\"schema\": 42, \"entries\": {}, \"digest\": \"{}\"}}",
            good_entries(),
            digest_of(&good_entries())
        );
        let (src, audit) = s.write(&dir);
        let errs = check(&src, &audit, &re);
        assert_eq!(
            errs[0],
            format!("manifest schema 不是 {MANIFEST_SCHEMA}：42"),
            "python 打的是 `42` 而不是 `'42'`"
        );
    }

    #[test]
    fn missing_files_are_reported_with_absolute_paths() {
        let re = url_re();
        let dir = crate::TempDir::new("audit-nofile");
        let src = dir.join("docs/audit/sources");
        std::fs::create_dir_all(src.join("snapshots")).expect("建目录应成功");
        let audit = dir.join("docs/audit");
        let errs = check(&src, &audit, &re);
        assert_eq!(errs.len(), 1);
        assert_eq!(
            errs[0],
            format!("缺 {}", src.join("registry.json").display())
        );

        std::fs::write(src.join("registry.json"), good_registry()).expect("写文件应成功");
        let errs = check(&src, &audit, &re);
        assert_eq!(
            errs[0],
            format!(
                "缺 {}（跑 python3 scripts/fetch-audit-sources.py）",
                src.join("manifest.json").display()
            )
        );
    }

    /// 笔记的扫描面：只 `.md`、不递归、不认隐藏文件。写成 `rglob` 会把 sources/ 自己扫进去。
    #[test]
    fn note_scan_skips_hidden_nested_and_non_markdown() {
        let re = url_re();
        let dir = crate::TempDir::new("audit-scan");
        let audit = dir.join("docs/audit");
        std::fs::create_dir_all(audit.join("sources/snapshots")).expect("建目录应成功");
        for (rel, text) in [
            ("a.md", "见 https://keep.gov.cn/a.html\n"),
            (".hidden.md", "见 https://hidden.gov.cn/a.html\n"),
            ("notes.txt", "见 https://txt.gov.cn/a.html\n"),
            ("sources/nested.md", "见 https://nested.gov.cn/a.html\n"),
        ] {
            let p = audit.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).expect("建父目录应成功");
            std::fs::write(&p, text).expect("写笔记应成功");
        }
        let mut errs = Vec::new();
        let urls = note_urls(&audit, &re, &mut errs);
        assert_eq!(errs, Vec::<String>::new());
        assert_eq!(
            urls.keys().cloned().collect::<Vec<_>>(),
            vec!["https://keep.gov.cn/a.html".to_string()],
            "隐藏 / 非 md / 子目录里的都不算笔记：{urls:?}"
        );
    }

    #[test]
    fn digest_recomputed_from_sorted_entries() {
        // 两条 entry 的书写顺序与 url 升序相反：digest 必须与顺序无关（python 按 url 排序）。
        let a = "[{\"url\": \"https://b.cn\", \"snapshot\": \"s\", \"bytes\": 1, \"sha256\": \"x\"}, \
                 {\"url\": \"https://a.cn\", \"snapshot\": \"t\", \"bytes\": 2, \"sha256\": \"y\"}]";
        let b = "[{\"url\": \"https://a.cn\", \"snapshot\": \"t\", \"bytes\": 2, \"sha256\": \"y\"}, \
                 {\"url\": \"https://b.cn\", \"snapshot\": \"s\", \"bytes\": 1, \"sha256\": \"x\"}]";
        assert_eq!(digest_of(a), digest_of(b));
        assert_eq!(
            digest_of(a),
            sha256_hex(b"https://a.cn\ny\n2\nhttps://b.cn\nx\n1\n",)
        );
    }

    /// `resolve_loose` 要能给出「不存在也可比对」的形态，否则缺失那条会拿相对路径去比集合。
    #[test]
    fn resolve_loose_works_on_absent_paths() {
        let dir = crate::TempDir::new("audit-resolve");
        let gone = dir.join("nope/deep.html");
        let got = resolve_loose(&gone);
        assert_eq!(got, dir.path.join("nope/deep.html"));
        assert!(got.starts_with(dir.path.canonicalize().unwrap()));
        // `..` 就地消解，不会把 `a/../b` 原样留给集合比对。
        let up = dir.join("nope/../other.html");
        assert_eq!(resolve_loose(&up), dir.path.join("other.html"));
    }

    #[test]
    fn cli_rejects_unknown_flag_and_positional() {
        let argv: Vec<String> = ["--root"].iter().map(|s| s.to_string()).collect();
        assert_eq!(cli(&argv), 2, "--root 缺值要报错");
        let argv: Vec<String> = ["--selftes"].iter().map(|s| s.to_string()).collect();
        assert_eq!(cli(&argv), 2, "开关拼错不能当没开");
        let argv: Vec<String> = ["/tmp"].iter().map(|s| s.to_string()).collect();
        assert_eq!(cli(&argv), 2, "不收位置参数");
    }

    #[test]
    fn the_cli_selftest_passes() {
        let re = url_re();
        assert_eq!(selftest(&re), 0);
    }
}
