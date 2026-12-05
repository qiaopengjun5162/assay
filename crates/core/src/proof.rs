//! 证明生成：把样例快照变成 Lean 定理，交给内核逐条穷举验证。
//!
//! 优先读证据包里的 `preview.json`——证的就是已经落盘并算过哈希的那份字节，
//! 而不是重新抓一遍。这样「证明对象」和「存证对象」是同一份数据。

use crate::api::CatalogSource;
use crate::lean;
use crate::model::{Dataset, ProofEntry};
use crate::util::safe_id;
use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

/// 分片目录（相对产物根）。
///
/// 为什么分片不取代 `TopProofs.lean`：分片是按数据集切的**派生件**，让人能
/// 只挑一个数据集单独 `lean` 一遍；合并入口才是发出去的那一份。两者都在，
/// 就多了一条约束——分片并起来必须恰好等于合并入口（见 [`shards_cover_merged`]）。
pub const SHARDS_DIR: &str = "proofs";
/// 分片清单（相对产物根）。T023 的目录校验拿它当账本。
pub const INDEX_FILE: &str = "proofs/index.json";
/// 分片清单格式版本。
pub const INDEX_SCHEMA: &str = "assay-proofs/v1";

pub struct ProofOutcome {
    pub theorems: usize,
    pub entries: usize,
    /// 落盘的分片数。正常情况下与 `entries` 相等；不等就是生成缺陷。
    pub shards: usize,
    pub passed: bool,
    pub lean_stdout: String,
}

/// 一个数据集对应的那一份：行定义块 + 它的定理 + 落盘文件名。
struct Piece {
    id: String,
    /// 在 `pick_top` 结果里的位置，也是 Lean 里的全局数据集编号 `k`。
    ///
    /// 不能拿 `pieces` 的下标代替：不可证的数据集被跳过，两个下标会错位，
    /// 于是 `picked[下标]` 取到的是别人——姓名、部门、空值率全串行。
    idx: usize,
    stem: String,
    block: String,
    theorems: Vec<String>,
    rows: usize,
    cols: usize,
    /// 样例指纹，与 `ProofEntry::sha256` 同源，构造时算一次。
    sha256: String,
}

/// 抽出模块里的定理行。
///
/// 只认行首 `theorem `——定理一定从行首开始（`lean::count_empty_theorem` 不缩进），
/// 而注释里的示例哪怕长得像定理也不会顶格。用行而不是正则，是为了让
/// 「分片与合并入口一致」这条断言本身能被读明白。
fn theorem_lines(module: &str) -> Vec<String> {
    module
        .lines()
        .filter(|l| l.starts_with("theorem "))
        .map(|l| l.trim_end().to_string())
        .collect()
}

/// 分片并起来是否**恰好**等于合并入口：按多重集比较，不多不少。
///
/// 为什么按多重集而不是集合：同一批里若把两个数据集拼成同一个分片文件名，
/// 后一份会盖掉前一份——集合比较会漏掉「少了一片定理」，多重集比较会红。
/// 用 `Vec<String>` 而非 `HashSet` 就是为了留住重数。
pub fn shards_cover_merged(shards: &[String], merged: &str) -> bool {
    let mut from_shards: Vec<String> = shards.iter().flat_map(|s| theorem_lines(s)).collect();
    let mut from_merged = theorem_lines(merged);
    from_shards.sort();
    from_merged.sort();
    from_shards == from_merged
}

/// 清掉上一次跑批留在分片目录里的 `.lean`。
///
/// 不清理会有一种很难看的假绿：这批只证了 30 个数据集，目录里却躺着上一批的
/// 500 份分片，`check-proofs` 传目录时「每片都通过」，看起来像是证了 500 个。
/// 清之前限定扩展名，且只动这个目录——这里不是用户的文件。
fn clear_stale_shards(dir: &Path) -> Result<()> {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(Error::Other(format!("{}：{e}", dir.display()))),
    };
    for item in rd.flatten() {
        let p = item.path();
        if p.extension().and_then(|s| s.to_str()) == Some("lean") {
            fs::remove_file(&p)?;
        }
    }
    Ok(())
}

pub fn prove_top(
    items: &[Dataset],
    top: usize,
    out_dir: &str,
    client: &dyn CatalogSource,
) -> Result<ProofOutcome> {
    prove_top_with(items, top, out_dir, client, run_lean)
}

/// 执行 Lean 内核。抽成函数是让「生成」与「验证」在测试里能分开：
/// 生成逻辑要能离线校验，不该因为机器上没装 lean 就一行都测不了。
fn run_lean(path: &Path) -> (bool, String) {
    match lean::lean_command().arg(path).output() {
        Ok(o) => (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr),
        ),
        Err(e) => (false, format!("无法执行 lean: {e}")),
    }
}

fn prove_top_with<F>(
    items: &[Dataset],
    top: usize,
    out_dir: &str,
    client: &dyn CatalogSource,
    verify: F,
) -> Result<ProofOutcome>
where
    F: Fn(&Path) -> (bool, String),
{
    let picked = crate::scoring::pick_top(items, top);

    let mut pieces: Vec<Piece> = Vec::new();
    // 分片文件名由 id 派生，而 `safe_id` 会把非 [A-Za-z0-9-_] 一律折成 `_`
    // 并截到 64 位——不同 id 撞同一个文件名是可能的（`a/b` 与 `a:b`）。
    // 撞了就加序号，而不是让后写的那份静默盖掉前一份。
    let mut taken: Vec<(String, String)> = Vec::new();

    for (k, d) in picked.iter().enumerate() {
        let rows = match load_rows(d, out_dir, client) {
            Some(r) if !r.is_empty() => r,
            _ => continue,
        };
        let header = &rows[0];
        let body = &rows[1..];
        if body.is_empty() {
            continue;
        }
        let ncols = header.len();
        let block = lean::rows_block(&d.name, k, body, ncols, d.empty_rate * 100.0);
        let mut theorems = Vec::new();
        for c in 0..ncols {
            let count = crate::matrix::per_col_empties(body, ncols)[c];
            theorems.push(lean::count_empty_theorem(k, c, count));
        }
        let base = safe_id(&d.id);
        let mut stem = base.clone();
        let mut n = 1;
        while taken.iter().any(|(s, id)| *s == stem && *id != d.id) {
            n += 1;
            stem = format!("{base}-{n}");
        }
        taken.push((stem.clone(), d.id.clone()));
        pieces.push(Piece {
            id: d.id.clone(),
            idx: k,
            stem,
            block,
            theorems,
            rows: body.len(),
            cols: ncols,
            sha256: fingerprint(&rows),
        });
    }

    // 分片先落盘：每片一个**自带 `rows_k` 定义**的独立模块。编号保留全局 `k`，
    // 于是分片是合并入口的字节子集，定理名逐字对得上，不需要任何重映射。
    let shard_dir = Path::new(out_dir).join(SHARDS_DIR);
    fs::create_dir_all(&shard_dir)?;
    clear_stale_shards(&shard_dir)?;
    let mut shard_sources: Vec<String> = Vec::new();
    let mut index: Vec<serde_json::Value> = Vec::new();
    for p in &pieces {
        let src = lean::module(std::slice::from_ref(&p.block), &p.theorems);
        fs::write(shard_dir.join(format!("{}.lean", p.stem)), &src)?;
        index.push(serde_json::json!({
            "id": p.id,
            // 分片保留全局编号，清单把编号写出来，读者才不必靠猜去对合并入口。
            "index": p.idx,
            "file": format!("{SHARDS_DIR}/{}.lean", p.stem),
            "theorems": p.theorems.len(),
            "rows": p.rows,
            "cols": p.cols,
        }));
        shard_sources.push(src);
    }
    fs::write(
        Path::new(out_dir).join(INDEX_FILE),
        serde_json::to_string_pretty(&serde_json::json!({
            "schema": INDEX_SCHEMA,
            "merged": "TopProofs.lean",
            "shards": index,
        }))?,
    )?;

    let blocks: Vec<String> = pieces.iter().map(|p| p.block.clone()).collect();
    let theorems: Vec<String> = pieces.iter().flat_map(|p| p.theorems.clone()).collect();
    let meta: Vec<ProofEntry> = pieces
        .iter()
        .map(|p| {
            let d = &picked[p.idx];
            ProofEntry {
                id: d.id.clone(),
                name: d.name.clone(),
                index: p.idx,
                dept: d.dept.clone(),
                rows: p.rows,
                cols: p.cols,
                empty_rate: d.empty_rate,
                all_empty_cols: d.all_empty_cols,
                missing_fields: d.missing_fields.clone(),
                sha256: p.sha256.clone(),
                source: Some(if evidence_exists(d, out_dir) {
                    "snapshot".into()
                } else {
                    "live".into()
                }),
            }
        })
        .collect();

    let module = lean::module(&blocks, &theorems);
    let lean_path = Path::new(out_dir).join("TopProofs.lean");
    fs::write(&lean_path, &module)?;

    // 落盘之后再断言：读的是**磁盘上真实的那几份字节**，不是内存里的变量。
    // 若分片与合并入口对不上，这是生成缺陷而不是数据问题，必须当场红——
    // 否则 `verify.txt` 会写 PASS，而读者拿分片复核时会看到另一套定理。
    let merged_on_disk = fs::read_to_string(&lean_path)?;
    let consistent = shards_cover_merged(&shard_sources, &merged_on_disk);

    let (passed, stdout) = if consistent {
        verify(&lean_path)
    } else {
        (
            false,
            format!(
                "分片与合并入口的定理集合不一致：{} 片 vs TopProofs.lean。\
                 这是生成缺陷（多半是分片文件名相撞），不是数据问题。",
                pieces.len()
            ),
        )
    };
    fs::write(
        Path::new(out_dir).join("verify.txt"),
        if passed {
            "PASS\n".to_string()
        } else {
            format!("FAIL\n{stdout}")
        },
    )?;
    fs::write(
        Path::new(out_dir).join("proofs.json"),
        serde_json::to_string_pretty(&meta)?,
    )?;

    let mut md = vec![
        // 标题会随 proofs.md 发给读者。「榜单」在我们的术语里是被禁的
        // 说法（带回排名语义），产物正文一律用「数据集目录」。
        format!("# 数据集目录前 {} 名的机器可复核证明", meta.len()),
        String::new(),
        format!(
            "运行 `lean TopProofs.lean` 的结果：**{}**",
            if passed { "PASS" } else { "FAIL" }
        ),
        String::new(),
        format!(
            "分片：`{SHARDS_DIR}/` 下 {} 份，每份可单独 `lean` 校验；`TopProofs.lean` 是合并入口，{} 条定理与分片逐一对应。",
            pieces.len(),
            theorems.len()
        ),
        String::new(),
        "| # | 数据集 | 样例 | 空值率 | 定理数 | 快照 SHA-256 |".into(),
        "|---|---|---|---|---|---|".into(),
    ];
    for m in &meta {
        md.push(format!(
            "| {} | {} | {}×{} | {:.1}% | {} | `{}…` |",
            m.index,
            m.name.chars().take(26).collect::<String>(),
            m.rows,
            m.cols,
            m.empty_rate * 100.0,
            m.cols,
            &m.sha256[..16]
        ));
    }
    fs::write(Path::new(out_dir).join("proofs.md"), md.join("\n") + "\n")?;

    Ok(ProofOutcome {
        theorems: theorems.len(),
        entries: meta.len(),
        shards: pieces.len(),
        passed,
        lean_stdout: stdout,
    })
}

fn evidence_exists(d: &Dataset, out_dir: &str) -> bool {
    Path::new(out_dir)
        .join("evidence")
        .join(safe_id(&d.id))
        .join("preview.json")
        .exists()
}

fn load_rows(d: &Dataset, out_dir: &str, client: &dyn CatalogSource) -> Option<Vec<Vec<String>>> {
    let path = Path::new(out_dir)
        .join("evidence")
        .join(safe_id(&d.id))
        .join("preview.json");
    if let Ok(bytes) = fs::read(&path) {
        // 快照优先，且由适配器解析——证明对象必须和存证对象是同一份字节。
        if let Ok(rows) = client.rows_from_raw(&bytes) {
            return Some(rows);
        }
    }
    client.rows(&d.id, 10).ok()
}

/// 与 Python `json.dumps(rows, ensure_ascii=False)` 同格式：分隔符带空格。
fn python_json(rows: &[Vec<String>]) -> String {
    let parts: Vec<String> = rows
        .iter()
        .map(|r| {
            let cells: Vec<String> = r
                .iter()
                .map(|c| serde_json::to_string(c).unwrap_or_else(|_| "\"\"".into()))
                .collect();
            format!("[{}]", cells.join(", "))
        })
        .collect();
    format!("[{}]", parts.join(", "))
}

/// 证明命题里用的**样例指纹**：对解析后的表格做一次规范化序列化再哈希。
///
/// 注意它和证据的 `sha256` 不是一回事：证据哈希算的是平台原始响应字节，
/// 这里的指纹算的是从那些字节解析出来的表格。两者绑在一起才能证明
/// 「证的是已落盘的那份 `preview.json`」——指纹能由证据文件重算出来，
/// 就说明证明不是拿现场重抓的数据生成的（见 `AGENTS.md` 不变量 2）。
pub fn fingerprint(rows: &[Vec<String>]) -> String {
    let mut h = Sha256::new();
    h.update(python_json(rows).as_bytes());
    crate::evidence::hex(&h.finalize())
}

/// 供 CLI 使用：`lean` 不在 PATH 时给出可操作的错误。
pub fn require_lean() -> Result<()> {
    lean::lean_command()
        .arg("--version")
        .output()
        .map(|_| ())
        .map_err(|_| Error::Other("找不到 lean，请先安装 elan/lean4".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::DatasetMeta;
    use crate::model::CatalogRecord;
    use serde_json::{json, Value};

    /// 只提供快照解析：这些测试把 `preview.json` 直接写到临时目录，
    /// 走「快照优先」路径，不需要任何网络。
    struct SnapshotSource;

    impl CatalogSource for SnapshotSource {
        fn platform(&self) -> &str {
            "测试平台"
        }
        fn catalog_page(&self, _: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
            Err(Error::Other("测试用不到目录".into()))
        }
        fn catalog_all(&self, _: usize) -> Result<Vec<CatalogRecord>> {
            Err(Error::Other("测试用不到目录".into()))
        }
        fn meta(&self, _: &str) -> Result<DatasetMeta> {
            Err(Error::Other("测试用不到元信息".into()))
        }
        fn rows(&self, _: &str, _: usize) -> Result<Vec<Vec<String>>> {
            Err(Error::Other("测试只走快照，不应联网".into()))
        }
        fn rows_from_raw(&self, raw: &[u8]) -> Result<Vec<Vec<String>>> {
            let v: Value = serde_json::from_slice(raw)
                .map_err(|e| Error::Other(format!("测试快照非法 JSON: {e}")))?;
            Ok(crate::api::preview_rows(&v))
        }
        fn detail_raw(&self, _: &str) -> Result<Vec<u8>> {
            Err(Error::Other("测试用不到原始详情".into()))
        }
        fn preview_raw(&self, _: &str, _: usize) -> Result<Vec<u8>> {
            Err(Error::Other("测试用不到原始预览".into()))
        }
    }

    fn tmpdir(tag: &str) -> crate::testtmp::TmpDir {
        crate::testtmp::TmpDir::new(&format!("proof-{tag}"))
    }

    fn dataset(id: &str, has_preview: i64) -> Dataset {
        Dataset {
            id: id.into(),
            name: format!("数据集{id}"),
            has_preview,
            declared_cols: 2,
            sample_cols: 2,
            sample_rows: 2,
            empty_rate: 0.25,
            ..Default::default()
        }
    }

    fn put_snapshot(dir: &Path, d: &Dataset, data: Value) {
        let p = dir
            .join("evidence")
            .join(safe_id(&d.id))
            .join("preview.json");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, serde_json::to_vec(&data).unwrap()).unwrap();
    }

    fn sample_rows() -> Value {
        json!({"result": {"data": [
            ["字段A", "字段B"],
            ["", "2"],
            ["v", null]
        ]}})
    }

    /// 生成的定理、元信息、快照来源都必须来自同一份落盘字节。
    /// 这里用假 Lean，机器没装 lean 也能验证生成侧。
    #[test]
    fn prove_top_generates_from_snapshot() {
        let dir = tmpdir("ok");
        let d = dataset("abc", 1);
        put_snapshot(&dir, &d, sample_rows());

        let out = prove_top_with(
            &[d.clone(), dataset("no-preview", 0)],
            10,
            dir.to_str().unwrap(),
            &SnapshotSource,
            |_| (true, "ok".into()),
        )
        .unwrap();
        assert_eq!(out.entries, 1, "没有样例的数据集不该进入证明");
        assert_eq!(out.theorems, 2, "两列应生成两条计数定理");
        assert!(out.passed);
        assert_eq!(out.lean_stdout, "ok");

        let proofs: Vec<serde_json::Value> =
            serde_json::from_slice(&fs::read(dir.join("proofs.json")).unwrap()).unwrap();
        assert_eq!(proofs.len(), 1);
        assert_eq!(proofs[0]["source"], "snapshot");
        assert_eq!(proofs[0]["id"], "abc");
        assert_eq!(proofs[0]["rows"], 2);
        assert_eq!(proofs[0]["sha256"].as_str().unwrap().len(), 64);

        assert!(
            String::from_utf8_lossy(&fs::read(dir.join("TopProofs.lean")).unwrap())
                .contains("theorem")
        );
        assert_eq!(
            fs::read_to_string(dir.join("verify.txt")).unwrap(),
            "PASS\n"
        );
        assert!(fs::read_to_string(dir.join("proofs.md"))
            .unwrap()
            .contains("PASS"));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// T022 的主断言：分片并起来**恰好**等于合并入口，而且每片都能单独站住。
    ///
    /// 「单独站住」在这里的含义是可离线检查的：每个分片自带 `rows_k` 定义、
    /// 自带 `countEmpty`、定理引用的是同一片里的 `rows_k`。这样别人拿走一个
    /// `.lean` 文件就能单独 `lean` 一遍，不用先拼回合并文件。
    #[test]
    fn shards_union_exactly_matches_the_merged_entry() {
        let dir = tmpdir("shards");
        let a = dataset("aaa", 1);
        let b = dataset("bbb", 1);
        put_snapshot(&dir, &a, sample_rows());
        put_snapshot(&dir, &b, sample_rows());

        let out = prove_top_with(&[a, b], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        assert_eq!(out.shards, 2, "两个可证数据集应落两份分片");
        assert_eq!(out.entries, 2);
        assert_eq!(out.theorems, 4, "2 列 × 2 个数据集");

        let merged = fs::read_to_string(dir.join("TopProofs.lean")).unwrap();
        let idx: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join(INDEX_FILE)).unwrap()).unwrap();
        assert_eq!(idx["schema"], INDEX_SCHEMA);
        assert_eq!(idx["merged"], "TopProofs.lean");
        let shards = idx["shards"].as_array().unwrap();
        assert_eq!(shards.len(), 2);

        let mut sources = Vec::new();
        for s in shards {
            let rel = s["file"].as_str().unwrap();
            let text = fs::read_to_string(dir.join(rel)).unwrap();
            let k = s["index"].as_u64().unwrap();
            // 自带定义，且定理不悬空：引用的 `rows_k` 就在同一份文件里。
            assert!(text.contains("def countEmpty"), "{rel} 缺计数函数");
            assert!(
                text.contains(&format!("def rows_{k} :")),
                "{rel} 缺 rows_{k} 定义，定理会悬空"
            );
            assert_eq!(
                s["theorems"].as_u64().unwrap() as usize,
                text.lines().filter(|l| l.starts_with("theorem ")).count(),
                "{rel} 清单登记的定理数与文件里实际条数不符"
            );
            sources.push(text);
        }
        assert!(
            shards_cover_merged(&sources, &merged),
            "分片定理集合与合并入口不一致"
        );

        // 合并入口覆盖两片：定理名带全局编号，能在分片里逐字找到。
        for s in shards {
            let text = fs::read_to_string(dir.join(s["file"].as_str().unwrap())).unwrap();
            for line in theorem_lines(&text) {
                assert!(merged.contains(&line), "合并入口里找不到分片定理：{line}");
            }
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 上一批留在 `proofs/` 里的分片必须清掉：否则「30 份全通过」会被读成
    /// 「上一批的 500 份也还证着」。
    #[test]
    fn stale_shards_from_a_previous_run_are_cleared() {
        let dir = tmpdir("stale");
        let d = dataset("abc", 1);
        put_snapshot(&dir, &d, sample_rows());
        let stale = dir.join(SHARDS_DIR);
        fs::create_dir_all(&stale).unwrap();
        fs::write(
            stale.join("last-batch.lean"),
            "theorem old : True := by decide",
        )
        .unwrap();

        prove_top_with(&[d], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        assert!(!stale.join("last-batch.lean").exists(), "旧分片没被清掉");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 两个 id 折成同一个文件名时不能静默互盖：加序号，两片都在。
    #[test]
    fn colliding_shard_names_get_a_suffix_instead_of_overwriting() {
        let dir = tmpdir("collide");
        let a = dataset("a/b", 1);
        let b = dataset("a:b", 1);
        put_snapshot(&dir, &a, sample_rows());
        put_snapshot(&dir, &b, sample_rows());

        let out = prove_top_with(&[a, b], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        assert_eq!(out.shards, 2);
        assert!(dir.join(SHARDS_DIR).join("a_b.lean").is_file());
        assert!(dir.join(SHARDS_DIR).join("a_b-2.lean").is_file());
        assert!(out.passed, "碰撞已处理，不该因此判失败");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 守卫本身要能红：少一条、多一条、重复一条都必须判不一致。
    #[test]
    fn shard_guard_rejects_missing_extra_and_duplicated_theorems() {
        let merged = lean::module(
            &["def rows_0 : List (List Nat) := [[0]]".into()],
            &[lean::count_empty_theorem(0, 0, 0)],
        );
        let shard = lean::module(
            &["def rows_0 : List (List Nat) := [[0]]".into()],
            &[lean::count_empty_theorem(0, 0, 0)],
        );
        assert!(shards_cover_merged(std::slice::from_ref(&shard), &merged));

        // 少一条
        let empty = lean::module(&["def rows_0 : List (List Nat) := [[0]]".into()], &[]);
        assert!(!shards_cover_merged(&[empty], &merged));

        // 多一条
        let extra = lean::module(
            &["def rows_1 : List (List Nat) := [[0]]".into()],
            &[lean::count_empty_theorem(1, 0, 0)],
        );
        assert!(!shards_cover_merged(&[shard.clone(), extra], &merged));

        // 同一条出现两次：集合比较会放过，多重集比较必须红。
        assert!(!shards_cover_merged(&[shard.clone(), shard], &merged));
    }

    /// Lean 失败时要把内核输出原样落盘，而不是只写 FAIL 让人猜。
    #[test]
    fn prove_top_keeps_lean_output_on_failure() {
        let dir = tmpdir("fail");
        let d = dataset("abc", 1);
        put_snapshot(&dir, &d, sample_rows());

        let out = prove_top_with(&[d], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (false, "error: unsolved goals".into())
        })
        .unwrap();
        assert!(!out.passed);
        assert_eq!(out.lean_stdout, "error: unsolved goals");
        let verify = fs::read_to_string(dir.join("verify.txt")).unwrap();
        assert!(verify.starts_with("FAIL\nerror: unsolved goals"));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 对应线上 109/500：平台只给表头，没有可证命题，跳过而不是硬凑定理。
    #[test]
    fn prove_top_skips_header_only_preview() {
        let dir = tmpdir("header");
        let d = dataset("abc", 1);
        put_snapshot(&dir, &d, json!({"result": {"data": [["字段A", "字段B"]]}}));

        let out = prove_top_with(&[d], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        assert_eq!(out.entries, 0);
        assert_eq!(out.theorems, 0);
        let proofs: Vec<serde_json::Value> =
            serde_json::from_slice(&fs::read(dir.join("proofs.json")).unwrap()).unwrap();
        assert!(proofs.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }
}
