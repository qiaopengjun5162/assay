//! 打审计包：把一次体检的产物压成一个可交付的单文件。
//!
//! 目标是 `docs/SUBMISSION.md` 的第一优先：**验的人不需要装我们的东西**。
//! 所以包本身必须自解释——解压后有 `VERIFY.md` 写明怎么做，`MANIFEST.sha256`
//! 是标准 `shasum` 格式，一条系统命令就能验完全部文件。
//!
//! 两条原则：
//!
//! 1. **不重新计算任何业务口径**。`evidence.json`、`proofs.json`、`summary.json`
//!    原样进包，一个字不改。包只是搬运工。重新生成一遍等于让包里出现「我们这次
//!    算的另一种结果」，那正是可复核最怕的东西。
//! 2. **可重现**。mtime 固定 0、uid/gid 固定 0、文件顺序排序。同样的输入打两次，
//!    字节完全一致——这样「包的哈希」本身也能当指纹用。

use crate::{Error, Result};
// 哈希的十六进制编码只有 `assay-judge::util::hex` 一份实现。本文件原先有一份
// 私有副本（`push_str(&format!)` 写法），输出逐字相同所以从未被发现——删掉它，
// 否则「大小写 / 位数」这类细节分叉时，只有产物哈希对不上才看得见。
use crate::util::hex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};

/// 进包的文件清单。顺序固定 = 打包结果可重现。
///
/// `provenance.json`（确权卡 + 合规表）是比赛版新增产物，旧跑批目录没有：
/// 存在就纳入封条，缺失则跳过，不破坏历史包的可重现性。
const ROOT_FILES: [&str; 12] = [
    "summary.json",
    "evidence.json",
    "proofs.json",
    "TopProofs.lean",
    "provenance.json",
    "admission.json",
    "field_baseline.json",
    "proofs_skipped.json",
    // 能被复算的东西（T040）：只给结论不给原始条目，读者没法把 summary 重算一遍。
    "run.json",
    "items.jsonl",
    "catalog_snapshot.json",
    // Lean 内核的原始输出（PASS/FAIL 那一行就在里面）。`proofs.json` 是我们的结论，
    // 这份是内核自己说的话——两者一起才叫「不是我们说的」。
    "verify.txt",
];

/// 产物目录里**故意不进包**的根文件，以及为什么。
///
/// 这张表是 T040 的判据：产物目录里多出一个新文件而这里没写、`ROOT_FILES` 也没收，
/// 就是「打包时漏了」——包照样能打出来，只是内容不全，而验的人看不出少了什么。
/// 理由栏必须回答「不进包会丢什么」，写不出来的就该进包。
const NOT_PACKED: [(&str, &str); 6] = [
    ("done.txt", "续跑账本，是过程状态不是结论；重跑会重新生成"),
    (
        "leaderboard.md",
        "由 summary.json 渲染出来的视图，包里有原始数据就够",
    ),
    (
        "leaderboard_dept.md",
        "同上：部门视图是渲染结果，不是新事实",
    ),
    (
        "explanations.json",
        "模型写的解释文本；不参与判定，也不参与复算，随包会让人以为它是证据",
    ),
    (
        "proofs.md",
        "`proofs.json` 的渲染版；结论与哈希都在 json 里，渲染版多一份只会分叉",
    ),
    (
        ".DS_Store 等隐藏文件",
        "系统垃圾文件，不以产物身份进包（扫描时按 `.` 开头跳过）",
    ),
];

pub struct PackOptions<'a> {
    /// 跑批产物目录，如 `out-full`
    pub out_dir: &'a str,
    /// 输出文件，如 `dist/assay-audit-2026-11-18.tar.gz`
    pub dest: &'a str,
    /// 体检基准日 `YYYY-MM-DD`，写进 MANIFEST 与包内目录名
    pub captured_at: &'a str,
    pub commit: Option<&'a str>,
    /// 可选签名器。给了就对**打好的包文件**做 detached 签名；没给就在包内明示「未签发」。
    pub signer: Option<&'a dyn Signer>,
}

/// 对整包做 detached 签名的能力。
///
/// 为什么抽成 trait 而不是在这里直接调 `gpg`：core 的单测不该要求机器上装了 gpg，
/// 更不该碰真实私钥。CLI 侧实现一个真调 gpg 的，测试侧实现一个「只写一个文件、
/// 返回固定指纹」的假签名器——两边验的是同一件事：**包内声明与实际产物一致**。
///
/// 约定（这条是契约，不是建议）：签名文件必须是 `<包文件>.asc`。
/// 包内 `signature.sigFile` 写的就是这个名字，签名器写到别处会被判错。
pub trait Signer {
    fn sign(&self, package: &Path) -> Result<SignedPackage>;
}

/// 一次签名产出的东西。`key` 是人能读的指纹/密钥标识，只打日志，不进包
/// （签完再改包就破坏签名，所以它只能在包外出现）。
#[derive(Debug)]
pub struct SignedPackage {
    pub sig_path: PathBuf,
    pub key: String,
}

#[derive(Debug)]
pub struct PackOutcome {
    pub files: usize,
    pub evidence_entries: usize,
    pub bytes_raw: u64,
    pub bytes_packed: u64,
    /// 有签名时是签名结果；没有就是 `None`，包里也写着「未签发」。
    pub signed: Option<SignedPackage>,
}

struct Item {
    /// 包内相对路径，始终用 `/` 分隔
    name: String,
    source: PathBuf,
    bytes: u64,
    sha256: String,
    /// `Some(包内目标路径)` 表示这一项是硬链接：字节只在目标那一项里出现一次。
    link_to: Option<String>,
}

pub fn pack(opts: &PackOptions<'_>) -> Result<PackOutcome> {
    validate_date(opts.captured_at)?;
    let out = Path::new(opts.out_dir);
    let root = format!("assay-audit-{}", opts.captured_at);

    let mut items: Vec<Item> = Vec::new();
    for f in ROOT_FILES {
        let p = out.join(f);
        // TopProofs.lean（没跑 prove 时）、provenance.json（旧跑批）、
        // admission.json（默认不开准入）、field_baseline.json（没挂外部字段清单）、
        // proofs_skipped.json（T030 之前跑的批次没有这份账）
        // 是可选产物，其余是硬要求。可选文件存在就纳入封条，不降低新产物的可追溯性。
        if !p.is_file() {
            if matches!(
                f,
                "TopProofs.lean"
                    | "provenance.json"
                    | "admission.json"
                    | "field_baseline.json"
                    | "proofs_skipped.json"
                    // 三个「能复算」的文件：老产物目录可能还没有它们（早期跑批没落
                    // run.json），所以缺了不判死；但**打出来的时候要让人看见缺了**，
                    // 静静跳过会让人以为包里能复算。
                    | "run.json"
                    | "items.jsonl"
                    | "catalog_snapshot.json"
                    // 老产物目录可能没有 verify.txt（那时 prove 只写 proofs.json）
                    | "verify.txt"
            ) {
                // 不静默：少一件就说少哪件，以及少了它意味着什么。
                // 两类缺口的后果不同，话也得分开说。
                if matches!(f, "run.json" | "items.jsonl" | "catalog_snapshot.json") {
                    eprintln!("  注意 包里没有 {f}：这份包只能验哈希，不能重算 summary");
                } else {
                    eprintln!("  注意 包里没有可选产物 {f}（没跑对应阶段时本来就没有）");
                }
                continue;
            }
            return Err(Error::Other(format!(
                "缺少 {}，先跑完 audit → evidence → prove → report 再打包",
                p.display()
            )));
        }
        items.push(measure(&p, f)?);
    }
    for (p, link) in evidence_files(&out.join("evidence"))? {
        let rel = p
            .strip_prefix(out)
            .map_err(|_| Error::Other(format!("路径越界：{}", p.display())))?;
        let name = slash(rel);
        let item = match link {
            None => measure(&p, &name)?,
            Some(target) => {
                let trel = target
                    .strip_prefix(out)
                    .map_err(|_| Error::Other(format!("路径越界：{}", target.display())))?;
                let tname = slash(trel);
                // 链接项的哈希与字节数跟目标完全一样——包内确实只有一份字节，
                // 清单照实列两条（解包后两个名字都读得到，`shasum -c` 照样过）。
                let t = items
                    .iter()
                    .find(|i| i.name == tname)
                    .ok_or_else(|| Error::Other(format!("硬链接目标没进清单：{tname}")))?;
                Item {
                    name,
                    source: p,
                    bytes: t.bytes,
                    sha256: t.sha256.clone(),
                    link_to: Some(tname),
                }
            }
        };
        items.push(item);
    }

    // 兜底：产物目录里还有别的根文件，既没进包也没登记理由——多半是新产物忘了
    // 加进 `ROOT_FILES`。不判死（目录里可能有人的临时笔记），但必须说出来：
    // 「包里少了一份本该在的东西」是验的人看不见的那种错。
    let packed: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
    let mut unlisted: Vec<String> = Vec::new();
    if let Ok(dir) = fs::read_dir(out) {
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !e.path().is_file() || name.starts_with('.') {
                continue; // 目录与隐藏文件（临时文件）都不算根产物
            }
            if packed.contains(&name.as_str()) || NOT_PACKED.iter().any(|(n, _)| *n == name) {
                continue;
            }
            unlisted.push(name);
        }
    }
    if !unlisted.is_empty() {
        unlisted.sort();
        eprintln!(
            "  注意 这些根文件既没进包也没登记理由：{}。要么加进 ROOT_FILES，\
             要么写进 NOT_PACKED 说明为什么不进",
            unlisted.join(" / ")
        );
    }

    let entries = evidence_entries(&out.join("evidence.json"))?;
    let raw: u64 = items.iter().map(|i| i.bytes).sum();

    let manifest = json!({
        "tool": "assay",
        "version": env!("CARGO_PKG_VERSION"),
        "capturedAt": opts.captured_at,
        "commit": opts.commit,
        // 明确写死范围：不写清楚，买方会以为这是全量证据
        "scope": "sample",
        "scopeNote": "证据为样例级（受证据生成数量限制），指标来自目录全量元数据；\
                      两者在 README 与页面文案中都按此口径表述。",
        "evidenceEntries": entries.len(),
        // 谁给的 ≠ 没被改过。这两件事分开放，读者才不会把「哈希全对」当成「来源可信」。
        "signature": signature_json(opts.signer.is_some(), opts.dest),
        "files": items
            .iter()
            .map(|i| json!({ "path": i.name, "bytes": i.bytes, "sha256": i.sha256 }))
            .collect::<Vec<_>>(),
        // 组合指纹：H(detail ‖ EVIDENCE_SPLIT ‖ preview)，与 evidence.json 同口径。
        // 分隔符的唯一定义在 evidence.rs::EVIDENCE_SPLIT（D57）。
        // 它证明「这两个响应属于同一次抓取」，单文件哈希证明不了这件事。
        "entries": entries,
        "verify": "shasum -a 256 -c MANIFEST.sha256",
    });
    let manifest_text = serde_json::to_string_pretty(&manifest)?;
    let verify_md = verify_doc(
        opts.captured_at,
        entries.len(),
        items.len() + 3,
        opts.commit,
        &signature_section(opts.signer.is_some(), opts.dest),
    )?;

    // MANIFEST.sha256 覆盖 MANIFEST.json 自身，形成完整链：改任何一个字节都对不上。
    // 它不包含自己（自我引用做不到）。
    let mut sha_lines = String::new();
    for (name, body) in [
        ("MANIFEST.json", manifest_text.as_bytes()),
        ("VERIFY.md", verify_md.as_bytes()),
    ] {
        sha_lines.push_str(&format!("{}  {}\n", hex(&Sha256::digest(body)), name));
    }
    for i in &items {
        sha_lines.push_str(&format!("{}  {}\n", i.sha256, i.name));
    }

    if let Some(dir) = Path::new(opts.dest).parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir)?;
        }
    }
    let file = File::create(opts.dest)?;
    let enc = flate2::GzBuilder::new()
        // 固定 mtime：否则同一份产物每次打包的字节都不同，包哈希就当不了指纹
        .mtime(0)
        .write(file, flate2::Compression::best());
    let mut tar = tar::Builder::new(enc);

    append_bytes(&mut tar, &root, "MANIFEST.json", manifest_text.as_bytes())?;
    append_bytes(&mut tar, &root, "VERIFY.md", verify_md.as_bytes())?;
    append_bytes(&mut tar, &root, "MANIFEST.sha256", sha_lines.as_bytes())?;
    for i in &items {
        match &i.link_to {
            Some(target) => append_link(&mut tar, &root, &i.name, target)?,
            None => append_file(&mut tar, &root, &i.name, &i.source)?,
        }
    }
    let enc = tar.into_inner()?;
    enc.finish()?.flush()?;

    // 签名在对整包做完之后。失败就把包删掉——留一个「看起来交付过、其实没签」的
    // 半成品，比直接失败危险得多：下一个人会把它当成已签名的包发出去。
    let signed = match opts.signer {
        None => None,
        Some(signer) => {
            let package = Path::new(opts.dest);
            match signer.sign(package) {
                Ok(done) => {
                    // 包里写的是 `<包文件>.asc`；签名器写到别处，包内声明就成了空话。
                    let want = sig_file_name(opts.dest);
                    let got = done
                        .sig_path
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if got != want {
                        let _ = fs::remove_file(package);
                        return Err(Error::Other(format!(
                            "签名文件必须叫 {want}，实际写到 {got}——包内声明与实际产物对不上"
                        )));
                    }
                    Some(done)
                }
                Err(e) => {
                    let _ = fs::remove_file(package);
                    return Err(e);
                }
            }
        }
    };

    let bytes_packed = fs::metadata(opts.dest)?.len();
    Ok(PackOutcome {
        files: items.len() + 3,
        evidence_entries: entries.len(),
        bytes_raw: raw,
        bytes_packed,
        signed,
    })
}

/// 包内 `signature` 段：把「谁给的」和「没被改」拆成两句话说。
///
/// 没签名时**必须**明示未签发。不写这一句，读者看到 `MANIFEST.sha256` 全绿，
/// 很容易顺推成「这包可信」——哈希只证明自洽，任何人都能重新打一个同样自洽的包。
fn signature_json(will_sign: bool, dest: &str) -> Value {
    if will_sign {
        json!({
            "state": "detached",
            "sigFile": sig_file_name(dest),
            "scope": "签名对象是整个 tar.gz，不是包内某个文件——所以签名在包外，\
                      包里写这份声明只是告诉你该去要哪个文件。",
            "verify": format!(
                "gpg --verify {} {}",
                sig_file_name(dest),
                package_file_name(dest)
            ),
        })
    } else {
        json!({
            "state": "unsigned",
            "note": "未签发：本包能证明「包内没被改」（MANIFEST.sha256），\
                     但不能证明「谁给的」。要来源保证，请让交付方对包文件做 detached 签名。",
            "howTo": "gpg --detach-sign --armor <包文件>；验证方跑 gpg --verify <包文件>.asc <包文件>",
        })
    }
}

/// 包内 VERIFY.md 里的一节，说清「这一包到底签没签」。
fn signature_section(will_sign: bool, dest: &str) -> String {
    if will_sign {
        format!(
            r#"**本包随附 detached 签名**：`{sig}`（与本包同目录）。

签名对象是**整个 tar.gz**，不是包内某个文件——签完再改包就破坏签名，
所以签名文件只能放在包外，包里写的只是这份声明。验证：

```bash
gpg --verify {sig} {pkg}
```

看到 `Good signature` 才说明「这个包确实出自那个密钥的持有人」。
**缺少 `{sig}` 时，签名这一层等于没有**——此时只有 `MANIFEST.sha256` 那一层的保证。
"#,
            sig = sig_file_name(dest),
            pkg = package_file_name(dest)
        )
    } else {
        r#"**本包未签发。**

`MANIFEST.sha256` 全绿只证明「包内没有任何一个字节被改过」，**证明不了「这包是谁做的」**：
任何人都能重新打一个同样自洽的包，哈希照样全对。

要来源保证，请交付方补一次 detached 签名：

```bash
gpg --detach-sign --armor assay-audit-<日期>.tar.gz        # 交付方
gpg --verify assay-audit-<日期>.tar.gz.asc assay-audit-<日期>.tar.gz   # 你
```
"#
        .to_string()
    }
}

/// 签名文件的文件名（不含目录）：`<包文件名>.asc`。这是 `Signer` 的契约。
fn sig_file_name(dest: &str) -> String {
    format!("{}.asc", package_file_name(dest))
}

fn package_file_name(dest: &str) -> String {
    Path::new(dest)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| dest.to_string())
}

fn measure(path: &Path, name: &str) -> Result<Item> {
    let (sha256, bytes) = sha256_file(path)?;
    Ok(Item {
        name: name.to_string(),
        source: path.to_path_buf(),
        bytes,
        sha256,
        link_to: None,
    })
}

fn append_bytes<W: Write>(
    tar: &mut tar::Builder<W>,
    root: &str,
    name: &str,
    body: &[u8],
) -> Result<()> {
    let mut h = header(body.len() as u64);
    tar.append_data(&mut h, format!("{root}/{name}"), body)
        .map_err(|e| Error::Other(format!("打包 {name} 失败：{e}")))
}

/// 流式写：证据总量可能到几百 MB，不能整份读进内存。
fn append_file<W: Write>(
    tar: &mut tar::Builder<W>,
    root: &str,
    name: &str,
    source: &Path,
) -> Result<()> {
    let f = File::open(source)?;
    let size = f.metadata()?.len();
    let mut h = header(size);
    tar.append_data(&mut h, format!("{root}/{name}"), BufReader::new(f))
        .map_err(|e| Error::Other(format!("打包 {name} 失败：{e}")))
}

fn header(size: u64) -> tar::Header {
    let mut h = tar::Header::new_gnu();
    h.set_size(size);
    h.set_mode(0o644);
    // 全零元数据：让同样输入产出同样字节，包哈希才能当指纹
    h.set_mtime(0);
    h.set_uid(0);
    h.set_gid(0);
    h.set_cksum();
    h
}

/// 硬链接条目：一条记录指向目标，字节不再搬第二遍。
///
/// `append_link` 只负责写链接名，entry type 得自己设——不设就是一个 0 字节的
/// 普通文件，解包后「两个名字内容一样」这件事会静默消失（`shasum -c` 会报
/// 空文件不匹配，至少不是假绿，但也不是我们要的样子）。
fn append_link<W: Write>(
    tar: &mut tar::Builder<W>,
    root: &str,
    name: &str,
    target: &str,
) -> Result<()> {
    let mut h = header(0);
    h.set_entry_type(tar::EntryType::Link);
    tar.append_link(&mut h, format!("{root}/{name}"), format!("{root}/{target}"))
        .map_err(|e| Error::Other(format!("打包 {name} 的硬链接失败：{e}")))
}

fn evidence_files(dir: &Path) -> Result<Vec<(PathBuf, Option<PathBuf>)>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut dirs: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    let mut out = Vec::with_capacity(dirs.len() * 2);
    for d in dirs {
        let detail = d.join("detail.json");
        let preview = d.join("preview.json");
        if detail.is_file() {
            out.push((detail.clone(), None));
            if preview.is_file() {
                // 只有「同一个 inode」才按硬链接进包——只信文件系统，不信索引里的
                // `sameBytes` 标记。目录被 `cp -r` 过、链接丢了，这里就照实存两份：
                // 包大一点不丢人，装作只存一份才是骗。
                let link = same_inode(&detail, &preview).then(|| detail.clone());
                out.push((preview, link));
            }
        } else if preview.is_file() {
            // 只剩一半（人工裁过的目录 / 旧产物）：照原样搬，不补不猜
            out.push((preview, None));
        }
    }
    Ok(out)
}

/// 两个路径是不是同一份字节（硬链接）。非 Unix 平台没有稳定接口读 inode
/// 序号，一律当「不是」——退化成存两份，正确性不受影响。
fn same_inode(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (fs::metadata(a), fs::metadata(b)) {
            (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        false
    }
}

/// 从 `evidence.json` 里取组合指纹。**原样搬运，不重算**：重算等于在包里放
/// 「我们这次算的另一个值」，那正是可复核要避免的。
fn evidence_entries(path: &Path) -> Result<Vec<Value>> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let v: Value = serde_json::from_slice(&fs::read(path)?)?;
    let items = v["items"].as_array().cloned().unwrap_or_default();
    Ok(items
        .into_iter()
        .filter_map(|e| {
            let id = e["id"].as_str()?;
            Some(json!({
                "id": id,
                "name": e["name"],
                "sha256": e["sha256"],
                "files": e["files"],
            }))
        })
        .collect())
}

fn verify_doc(
    captured_at: &str,
    entries: usize,
    files: usize,
    commit: Option<&str>,
    signature: &str,
) -> Result<String> {
    let commit_line = commit
        .map(|c| format!("- 产生产物的 commit：`{c}`\n"))
        .unwrap_or_default();
    // 清单不列自己，所以列进行数比文件总数少 1
    let listed = files.saturating_sub(1);
    Ok(format!(
        r#"# 怎么验证这个包

包内容：{files} 个文件（其中 {listed} 条列进 `MANIFEST.sha256`——清单不列自己）、
{entries} 条证据，体检基准日 {captured_at}。
{commit_line}
## 一条命令验完所有文件

```bash
shasum -a 256 -c MANIFEST.sha256
```

macOS / Linux 自带 `shasum`。Windows 用 PowerShell：

```powershell
Get-Content MANIFEST.sha256 | ForEach-Object {{
  $h, $p = $_ -split '  ', 2
  if ((Get-FileHash $p -Algorithm SHA256).Hash.ToLower() -ne $h) {{ Write-Error "不匹配：$p" }}
}}
```

全部 `OK` 说明包内没有任何一个字节被改过。**这一步不需要装我们的软件。**

## 谁给的：签名

{signature}

## 两级校验的区别

- **单文件哈希**（`MANIFEST.sha256`）：证明「这个文件没被改」。
- **组合指纹**（`MANIFEST.json` 的 `entries[].sha256`）：证明「同一条数据的
  detail 与 preview 来自同一次抓取」，算法以 `evidence.rs::EVIDENCE_SPLIT` 为唯一分隔符定义（D57）。
  单文件哈希证明不了这件事——把别人家的两个响应拼在一起，单文件哈希照样全对。

组合指纹的复核需要工具，`assay verify-evidence` 做的就是这个（本项目内部用）。
包交给外部时，只要单文件哈希通过、而 `entries[].sha256` 与 `evidence.json`
里的记录一致，就已经排除了「事后调包单个文件」这一类问题。

## 想把结论重算一遍

包里有三样东西够你把 `summary.json` 重新算出来（如果它们都在包内，
`MANIFEST.json` 的 `files` 里能看到）：

| 文件 | 重算时用来做什么 |
|---|---|
| `items.jsonl` | 逐条体检结果，一行一条记录 |
| `catalog_snapshot.json` | 目录快照，滞后天数与部门维度从它来 |
| `run.json` | 这批是怎么跑出来的：源、条数、参数、程序版本、规则表指纹、编译器与依赖集 |

```bash
# 用本项目的程序（同一个版本，`run.json` 的 engine.version 写着是哪个）
./assay --out <解压目录> report
# 得到的 summary.json 应与包内那份一致；不一致说明口径或代码版本变了
```

不装我们的程序也能算：口径逐条写在 `docs/BOUNDARIES_ZH.md`（算什么 / 不算什么）
与 `crates/judge/src/checks.rs`（阈值与权重）里，`run.json` 的 `engine.checks`
是那张表的指纹——你算出来再取一次指纹，就知道是不是同一套规则。

## 范围声明

- **证据是样例级**：{entries} 条，受证据生成数量限制，不是全部数据集。
- **指标来自目录全量元数据**，与证据的条数不是一回事。
- 本项目**明确不评价数据准确性**——没有权威源，评了就是编。这里评的是
  规范性（字段是否一致、是否有空值、更新是否停更）与可复核性。

## 文件说明

| 文件 | 是什么 |
|---|---|
| `summary.json` | 本次体检的聚合指标 |
| `evidence.json` | 证据索引（每条的组合指纹与文件清单）|
| `evidence/` | 原始接口响应，`detail.json` + `preview.json`，未做任何改写（两段字节完全相同时磁盘上只占一份，第二个名字是硬链接；`evidence.json` 的 `sameBytes` 标了这件事）|
| `proofs.json` | 每条证明的结论与哈希 |
| `proofs_skipped.json` | 全量账：多少条没给样例、多少条被 `--top` 截断、纳入的里多少条按原因没证（四格之和等于全量）|
| `TopProofs.lean` | Lean 4 定理源文件，可独立交给 Lean 校验 |
| `run.json` | 这批是怎么跑出来的（源、参数、程序版本、commit、规则指纹、编译器）|
| `items.jsonl` | 逐条体检结果（重算 `summary.json` 的输入）|
| `catalog_snapshot.json` | 目录全量快照（滞后天数与部门维度的来源）|
| `MANIFEST.json` | 清单与元信息 |
| `MANIFEST.sha256` | 标准 shasum 清单 |

上面三样是「能复算」的那类文件。早期产物目录里可能没有它们（那时还没落 `run.json`），
`MANIFEST.json` 里没列就是没进包——**没列不等于空文件**，别按空值去算。
"#
    ))
}

fn sha256_file(path: &Path) -> Result<(String, u64)> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        total += n as u64;
    }
    Ok((hex(&h.finalize()), total))
}

/// 包内路径一律 `/`：Windows 上 `Path::display()` 会给 `\`，解压到 Unix 就是一 堆
/// 名字带反斜杠的平铺文件。
fn slash(p: &Path) -> String {
    p.components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn validate_date(s: &str) -> Result<()> {
    let b = s.as_bytes();
    let ok = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if !ok {
        return Err(Error::Other(format!(
            "--captured-at 要 YYYY-MM-DD（零填充），收到：{s}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_gives_posix_separators() {
        assert_eq!(
            slash(Path::new("evidence/a__/detail.json")),
            "evidence/a__/detail.json"
        );
    }

    #[test]
    fn date_validation_rejects_sloppy_input() {
        assert!(validate_date("2026-11-18").is_ok());
        for bad in ["2026/11/18", "2026-1-8", ""] {
            assert!(validate_date(bad).is_err(), "本该拒绝 {bad:?}");
        }
    }

    #[test]
    fn pack_is_reproducible_and_hashes_line_up() {
        let dir = crate::testtmp::TmpDir::new("pack");
        fs::create_dir_all(dir.join("evidence/abc__")).unwrap();
        fs::write(dir.join("summary.json"), br#"{"audited":1}"#).unwrap();
        fs::write(
            dir.join("evidence.json"),
            r#"{"items":[{"id":"abc==","name":"样例","sha256":"deadbeef","files":["evidence/abc__/detail.json"]}]}"#
                .as_bytes(),
        )
        .unwrap();
        fs::write(dir.join("proofs.json"), b"[]").unwrap();
        fs::write(dir.join("evidence/abc__/detail.json"), b"{}").unwrap();
        fs::write(dir.join("evidence/abc__/preview.json"), b"{}").unwrap();

        let a = dir.join("a.tar.gz");
        let b = dir.join("b.tar.gz");
        let mk = |dest: &Path| {
            let dest = dest.to_string_lossy().to_string();
            pack(&PackOptions {
                out_dir: dir.to_str().unwrap(),
                dest: &dest,
                captured_at: "2026-11-18",
                commit: Some("abc1234"),
                signer: None,
            })
            .unwrap()
        };
        let oa = mk(&a);
        mk(&b);
        assert_eq!(oa.evidence_entries, 1);
        assert!(oa.files >= 6, "至少 4 个根文件 + 2 个证据文件 + MANIFEST");

        let bytes_a = fs::read(&a).unwrap();
        let bytes_b = fs::read(&b).unwrap();
        assert_eq!(
            bytes_a, bytes_b,
            "同样输入两次打包必须字节一致（mtime 已固定为 0）"
        );

        // 解包核对：MANIFEST.sha256 的每一行都必须与包内实际文件对得上
        let dec = flate2::read::GzDecoder::new(&bytes_a[..]);
        let mut ar = tar::Archive::new(dec);
        let mut found: Vec<(String, Vec<u8>)> = Vec::new();
        for e in ar.entries().unwrap() {
            let mut e = e.unwrap();
            let path = e.path().unwrap().to_string_lossy().to_string();
            let mut buf = Vec::new();
            e.read_to_end(&mut buf).unwrap();
            found.push((path, buf));
        }
        let sha = found
            .iter()
            .find(|(p, _)| p.ends_with("MANIFEST.sha256"))
            .map(|(_, b)| String::from_utf8(b.clone()).unwrap())
            .expect("包里必须有 MANIFEST.sha256");
        assert!(!sha.is_empty());
        for line in sha.lines() {
            let (want, name) = line.split_once("  ").expect("shasum 格式是 两个空格");
            let (path, body) = found
                .iter()
                .find(|(p, _)| p.ends_with(name))
                .unwrap_or_else(|| panic!("清单里列了 {name}，包里没有"));
            assert!(
                path.starts_with("assay-audit-2026-11-18/"),
                "包根目录名不对：{path}"
            );
            assert_eq!(hex(&Sha256::digest(body)), want, "{name} 的哈希对不上");
        }
    }

    /// 造一份「两段字节相同」的证据：可选项 `link` 决定第二个名字是硬链接
    /// 还是另写一份，用来量化「只存一份」到底省了多少。
    fn pair_fixture(name: &str, link: bool) -> crate::testtmp::TmpDir {
        let dir = crate::testtmp::TmpDir::new(name);
        fs::create_dir_all(dir.join("evidence/abc__")).unwrap();
        fs::write(dir.join("summary.json"), br#"{"audited":1}"#).unwrap();
        fs::write(
            dir.join("evidence.json"),
            r#"{"items":[{"id":"abc==","name":"样例","sha256":"deadbeef","files":["evidence/abc__/detail.json","evidence/abc__/preview.json"],"sameBytes":true}]}"#
                .as_bytes(),
        )
        .unwrap();
        fs::write(dir.join("proofs.json"), b"[]").unwrap();
        // 伪随机字节：gzip 压不动，两份 vs 一份的体积差才量得出来
        let mut x: u64 = 0x2545_F491_4F6C_DD1D;
        let body: Vec<u8> = (0..64 * 1024)
            .map(|_| {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (x >> 33) as u8
            })
            .collect();
        let detail = dir.join("evidence/abc__/detail.json");
        fs::write(&detail, &body).unwrap();
        let preview = dir.join("evidence/abc__/preview.json");
        if link {
            fs::hard_link(&detail, &preview).unwrap();
        } else {
            fs::write(&preview, &body).unwrap();
        }
        dir
    }

    fn pack_to(dir: &crate::testtmp::TmpDir, name: &str) -> Vec<u8> {
        let dest = dir.join(name).to_string_lossy().to_string();
        pack(&PackOptions {
            out_dir: dir.to_str().unwrap(),
            dest: &dest,
            captured_at: "2026-11-18",
            commit: None,
            signer: None,
        })
        .unwrap();
        fs::read(dir.join(name)).unwrap()
    }

    /// 同响应的两个名字都留着，但包里只出现一份字节。
    #[cfg(unix)]
    #[test]
    fn hardlinked_pair_is_packed_once() {
        let deduped = pair_fixture("pack-dedupe", true);
        let doubled = pair_fixture("pack-doubled", false);
        let small = pack_to(&deduped, "a.tar.gz");
        let big = pack_to(&doubled, "b.tar.gz");
        assert!(
            small.len() < big.len(),
            "去重后的包必须更小：{} vs {}",
            small.len(),
            big.len()
        );
        // 同样输入打两次，字节一致（链接条目也得是确定的）
        assert_eq!(small, pack_to(&deduped, "c.tar.gz"));

        let dec = flate2::read::GzDecoder::new(&small[..]);
        let mut ar = tar::Archive::new(dec);
        let mut link_seen = false;
        for e in ar.entries().unwrap() {
            let e = e.unwrap();
            let path = e.path().unwrap().to_string_lossy().to_string();
            let target = e
                .link_name()
                .unwrap()
                .map(|p| p.to_string_lossy().to_string());
            if path.ends_with("/evidence/abc__/preview.json") {
                assert_eq!(
                    e.header().entry_type(),
                    tar::EntryType::Link,
                    "同 inode 的一对必须按硬链接进包，不能悄悄存两份"
                );
                assert_eq!(
                    target.as_deref(),
                    Some("assay-audit-2026-11-18/evidence/abc__/detail.json"),
                    "链接要指向包内那份，不是指向宿主机的绝对路径"
                );
                link_seen = true;
            }
        }
        assert!(link_seen, "包里没找到 preview.json 这一条");
    }

    /// 目录被 `cp -r` 过、硬链接丢了：**照样正确**，只是回到存两份。
    /// 这条防的是「按索引里的 sameBytes 直接判链接」——那会打出一个指向
    /// 不存在字节的包。
    #[cfg(unix)]
    #[test]
    fn broken_link_falls_back_to_two_full_files() {
        let dir = pair_fixture("pack-broken-link", true);
        let preview = dir.join("evidence/abc__/preview.json");
        let body = fs::read(dir.join("evidence/abc__/detail.json")).unwrap();
        fs::remove_file(&preview).unwrap();
        fs::write(&preview, &body).unwrap(); // 同一份字节，但不再是同一个 inode
        let tar_bytes = pack_to(&dir, "x.tar.gz");

        let dec = flate2::read::GzDecoder::new(&tar_bytes[..]);
        let mut ar = tar::Archive::new(dec);
        let mut preview_type = None;
        for e in ar.entries().unwrap() {
            let e = e.unwrap();
            if e.path()
                .unwrap()
                .to_string_lossy()
                .ends_with("/evidence/abc__/preview.json")
            {
                preview_type = Some(e.header().entry_type());
            }
        }
        assert_eq!(
            preview_type,
            Some(tar::EntryType::Regular),
            "链接已断还当链接打包，等于让包里的 preview 指向不该指的字节"
        );
    }

    #[test]
    fn missing_required_artifact_fails_loudly() {
        let dir = crate::testtmp::TmpDir::new("pack-missing");
        fs::write(dir.join("summary.json"), b"{}").unwrap();
        let dest = dir.join("x.tar.gz").to_string_lossy().to_string();
        let err = pack(&PackOptions {
            out_dir: dir.to_str().unwrap(),
            dest: &dest,
            captured_at: "2026-11-18",
            commit: None,
            signer: None,
        })
        .unwrap_err();
        assert!(
            err.to_string().contains("evidence.json"),
            "报错要说清缺哪个：{err}"
        );
    }

    /// 一个最小可打包的产物目录（summary + evidence 索引 + 一份证据 + 证明）。
    fn site(name: &str) -> crate::testtmp::TmpDir {
        let dir = crate::testtmp::TmpDir::new(name);
        fs::create_dir_all(dir.join("evidence/abc__")).unwrap();
        fs::write(dir.join("summary.json"), br#"{"audited":1}"#).unwrap();
        fs::write(
            dir.join("evidence.json"),
            r#"{"items":[{"id":"abc==","name":"样例","sha256":"deadbeef","files":["evidence/abc__/detail.json"]}]}"#
                .as_bytes(),
        )
        .unwrap();
        fs::write(dir.join("proofs.json"), b"[]").unwrap();
        fs::write(dir.join("evidence/abc__/detail.json"), b"{}").unwrap();
        fs::write(dir.join("evidence/abc__/preview.json"), b"{}").unwrap();
        dir
    }

    /// 解包成 (包内相对路径, 字节)。签名相关断言全靠它读包内文件。
    fn unpack(dest: &Path) -> Vec<(String, Vec<u8>)> {
        let bytes = fs::read(dest).unwrap();
        let dec = flate2::read::GzDecoder::new(&bytes[..]);
        let mut ar = tar::Archive::new(dec);
        let mut out = Vec::new();
        for e in ar.entries().unwrap() {
            let mut e = e.unwrap();
            let path = e.path().unwrap().to_string_lossy().to_string();
            let mut buf = Vec::new();
            e.read_to_end(&mut buf).unwrap();
            out.push((path, buf));
        }
        out
    }

    fn file_in_package(dest: &Path, suffix: &str) -> String {
        let found = unpack(dest);
        let (_, body) = found
            .iter()
            .find(|(p, _)| p.ends_with(suffix))
            .unwrap_or_else(|| panic!("包里没有 {suffix}"));
        String::from_utf8(body.clone()).unwrap()
    }

    /// 假签名器：写一个文件、返回固定指纹，不碰 gpg、不碰私钥。
    /// `path` 为 `None` 时按契约写 `<包文件>.asc`；`fail` 用来验「失败要删包」。
    struct FakeSigner {
        path: Option<PathBuf>,
        fail: bool,
    }

    impl Signer for FakeSigner {
        fn sign(&self, package: &Path) -> Result<SignedPackage> {
            if self.fail {
                return Err(Error::Other("假签名器：故意失败".into()));
            }
            let sig = match &self.path {
                Some(p) => p.clone(),
                None => PathBuf::from(format!("{}.asc", package.display())),
            };
            fs::write(&sig, b"-----BEGIN PGP SIGNATURE-----\n")?;
            Ok(SignedPackage {
                sig_path: sig,
                key: "DEADBEEFDEADBEEF".into(),
            })
        }
    }

    fn pack_with(
        dir: &crate::testtmp::TmpDir,
        name: &str,
        signer: Option<&dyn Signer>,
    ) -> Result<PackOutcome> {
        let dest = dir.join(name).to_string_lossy().to_string();
        pack(&PackOptions {
            out_dir: dir.to_str().unwrap(),
            dest: &dest,
            captured_at: "2026-11-18",
            commit: None,
            signer,
        })
    }

    #[test]
    fn unsigned_pack_says_so_in_both_the_manifest_and_the_verifier_doc() {
        let dir = site("pack-unsigned");
        let dest = dir.join("u.tar.gz");
        let o = pack_with(&dir, "u.tar.gz", None).unwrap();
        assert!(o.signed.is_none());

        let manifest: Value =
            serde_json::from_str(&file_in_package(&dest, "MANIFEST.json")).unwrap();
        assert_eq!(manifest["signature"]["state"], "unsigned");
        let note = manifest["signature"]["note"].as_str().unwrap();
        assert!(note.contains("未签发"), "未签发必须写出来：{note}");
        assert!(
            note.contains("谁给的"),
            "要说清它证明不了「谁给的」，否则读者会把哈希全绿当成来源可信：{note}"
        );

        let doc = file_in_package(&dest, "VERIFY.md");
        assert!(doc.contains("本包未签发"), "VERIFY.md 也要写明");
        assert!(
            doc.contains("gpg --detach-sign"),
            "未签发时得告诉对方怎么补签名"
        );
    }

    #[test]
    fn a_signed_pack_points_at_the_asc_sitting_next_to_it() {
        let dir = site("pack-signed");
        let dest = dir.join("s.tar.gz");
        let signer = FakeSigner {
            path: None,
            fail: false,
        };
        let o = pack_with(&dir, "s.tar.gz", Some(&signer)).unwrap();
        let signed = o.signed.expect("签名成功后 outcome 必须带出来");
        assert_eq!(signed.sig_path.file_name().unwrap(), "s.tar.gz.asc");
        assert!(signed.sig_path.exists(), "签名文件要真的落盘");

        let manifest: Value =
            serde_json::from_str(&file_in_package(&dest, "MANIFEST.json")).unwrap();
        assert_eq!(manifest["signature"]["state"], "detached");
        assert_eq!(manifest["signature"]["sigFile"], "s.tar.gz.asc");
        assert_eq!(
            manifest["signature"]["verify"], "gpg --verify s.tar.gz.asc s.tar.gz",
            "包内给出的验证命令必须能照抄"
        );

        let doc = file_in_package(&dest, "VERIFY.md");
        assert!(doc.contains("随附 detached 签名"));
        assert!(
            doc.contains("缺少 `s.tar.gz.asc` 时"),
            "要说清「少了 .asc 就等于没签」，不然包里写着随附签名会被当成已验过"
        );
    }

    #[test]
    fn a_signer_writing_somewhere_else_is_rejected_and_leaves_no_package() {
        let dir = site("pack-wrong-sig-name");
        let stray = dir.join("elsewhere.asc");
        let signer = FakeSigner {
            path: Some(stray),
            fail: false,
        };
        let err = pack_with(&dir, "w.tar.gz", Some(&signer)).unwrap_err();
        assert!(
            err.to_string().contains("必须叫"),
            "要说清契约是 <包文件>.asc：{err}"
        );
        assert!(
            !dir.join("w.tar.gz").exists(),
            "包内声明与实际签名对不上时，不能留着包——它与声明不符"
        );
    }

    #[test]
    fn a_failing_signer_deletes_the_package_instead_of_leaving_a_half_truth() {
        let dir = site("pack-sign-fail");
        let signer = FakeSigner {
            path: None,
            fail: true,
        };
        let err = pack_with(&dir, "f.tar.gz", Some(&signer)).unwrap_err();
        assert!(err.to_string().contains("故意失败"), "{err}");
        assert!(
            !dir.join("f.tar.gz").exists(),
            "签名失败却留下一个看着像成品、实际没签的包，比直接失败更危险"
        );
    }

    // ---- T040：产物目录 ↔ 包内清单，缺一项就得红 ----

    /// 造出「一条真跑批会产出的全部根产物」，逐个核对它们都有去处：
    /// 要么在 `ROOT_FILES`（进包），要么在 `NOT_PACKED`（写明为什么不进）。
    ///
    /// 这条测试防的是**新产物忘了加进清单**：包照样能打出来，只是内容不全，
    /// 而验的人看不出少了什么——他会以为「包里就是这些」。
    #[test]
    fn every_root_artifact_is_either_packed_or_has_a_reason() {
        let dir = crate::testtmp::TmpDir::new("pack-list");
        let artifacts: [(&str, &[u8]); 12] = [
            ("summary.json", br#"{"audited":1}"#),
            ("evidence.json", br#"{"items":[]}"#),
            ("proofs.json", b"[]"),
            ("TopProofs.lean", b""),
            ("provenance.json", b"{}"),
            ("admission.json", b"{}"),
            ("field_baseline.json", b"{}"),
            ("proofs_skipped.json", b"{}"),
            ("run.json", br#"{"schema":"assay-run/v1"}"#),
            ("items.jsonl", b"{\"id\":\"a\"}\n"),
            (
                "catalog_snapshot.json",
                br#"{"schema":"assay-catalog/v1","items":[]}"#,
            ),
            ("verify.txt", b"PASS\n"),
        ];
        for (name, body) in artifacts {
            fs::write(dir.join(name), body).unwrap();
        }
        for (name, _) in NOT_PACKED {
            fs::write(dir.join(name), b"x").unwrap();
        }
        fs::create_dir_all(dir.join("evidence")).unwrap();

        let dest_dir = crate::testtmp::TmpDir::new("pack-list-dest");
        let dest = dest_dir.join("pkg.tar.gz");
        pack(&PackOptions {
            out_dir: dir.to_str().unwrap(),
            dest: dest.to_str().unwrap(),
            captured_at: "2026-11-18",
            commit: None,
            signer: None,
        })
        .expect("齐全的产物目录必须能打包");

        let manifest: Value =
            serde_json::from_str(&file_in_package(&dest, "MANIFEST.json")).unwrap();
        let listed: std::collections::BTreeSet<String> = manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["path"].as_str().unwrap().to_string())
            .collect();

        for f in ROOT_FILES {
            assert!(listed.contains(f), "ROOT_FILES 里的 {f} 没进包");
        }
        for (f, why) in NOT_PACKED {
            assert!(
                !listed.contains(f),
                "{f} 登记为「不进包」，却出现在清单里——登记过期了（{why}）"
            );
            assert!(
                dir.join(f).exists(),
                "{f} 已登记不进包，但产物目录里根本没有它——这条登记该删了，\
                 否则它会一直替一个不存在的文件开脱"
            );
        }

        // 目录里每个根文件都要有去处：不在清单里，就必须在登记表里。
        for e in fs::read_dir(dir.path()).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !e.path().is_file() || name.starts_with('.') {
                continue;
            }
            let known = listed.contains(&name) || NOT_PACKED.iter().any(|(n, _)| *n == name);
            assert!(
                known,
                "{name} 既没进包也没登记理由——新产物忘了加清单，包里就少了它"
            );
        }
    }
}
