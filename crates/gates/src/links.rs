//! 死链门禁：把「改个文件名，读者点进去 404」从人记变成可判定。
//!
//! 迁自 `scripts/check-links.py`（321 行）。只查两类会真的让人点不开的问题：相对路径的目标
//! 不存在，以及 `#锚点` 在本文件或目标 `.md` 里没有对应标题。刻意忽略外链、`mailto:` 这类
//! scheme、围栏代码块与行内反引号里的内容。移植方法与「只允许更红」的口径见 D133，
//! 上一批（terms）的处置见 D134，本批的依赖取舍见 D135。
//!
//! ## 一条先于全部判据的事实：真实树上**锚点这条路是死的**
//!
//! 实测（`.workbuddy/links-probe2.py` 与给 `slugs_of` 挂的探针）：当前仓库 `113 个文件 /
//! 227 条链接 / 0 条失效`，而 `](#...)` 形状的链接**一条都没有**，`slugs_of` 被调用 **0 次**。
//! 也就是说 GitHub slug、去重计数、`<a id>` 那整层在真实树上完全不跑。后果有两条，都要写清：
//!
//! - 真实树对账**证明不了** slug 层。那一层的对齐证据只能来自合成样本（见
//!   `.workbuddy/links-recon.md` 的四层基准），拿「真实树全绿」当「slug 写对了」是假的；
//! - 反过来，227 条链接逐条的解析结果必须打出来（`--facts`），否则「0 条失效」和「一条链都没
//!   读到」是同一个答案——零命中的门禁最容易被空扫描蒙过去。
//!
//! ## 三处必须照搬、不能「顺手写对」的地方
//!
//! 1. [`inline_code_at`] 的反向引用会**缩短定界符**。`` ```a`` ``（三开二闭）匹配的不是
//!    「吃掉两个反引号剩一个」，而是把 `` ` `` 开头的定界符退化成两个、整段 `(0,6)` 吃光。
//!    所以候选长度必须**从长往短**试，每个长度内部内容取最短。样本见单测。
//! 2. [`strip_html_comments`] 把注释换成**等长空格**，而注释体里的 `\n` 也一起变成空格 ——
//!    跨行注释因此把后续标题的行号整体前移。全树 70 处注释里有 **6 处跨行**，全在
//!    `docs/PITCH.md`，所以这条门禁此刻报出的行号本来就是「塌缩后的坐标」。照搬，不修。
//! 3. [`resolve_target`] 的 `startswith("#")` 分支在生产路径上是**死代码**：`check` 在调用它
//!    之前已对纯锚点单独 continue。分支要留着（删它等于改函数语义），但**不许**顺手把
//!    `check` 里那个提前分支合并进来 —— 合并后纯锚点改走 `partition("#")`，空 `path_part`
//!    会返回 `md_path` 而不是 `None`，报错文案从「本文件没有锚点」变成「目标文件里没有锚点」。
//!
//! ## 依赖与 Unicode 版本
//!
//! slug 的保留判据 `ch.isalnum() or unicodedata.category(ch).startswith("M")` 在本实现里写成
//! [`category_abbr`] 首字母 ∈ L∪M∪N **加两张覆盖表**。下面四组数都是穷举 1,112,064 个码点实测的：
//!
//! - 基准 CPython 3.15.2（unidata 17.0.0）上 `isalnum ≡ 类别首字母 ∈ LN` 有 **0 个反例**，两条式子
//!   逐字同构（不是近似）；
//! - crate(16.0.0) 的类别表是基准表的**严格子集**：python 多判 LN 4,657 个 / M 42 个（合成 34 段），
//!   而 crate 多判两个方向都是 **0**。段全是 17.0 新增块（Sidetic、Tolong Siki、Beria Erfe，
//!   光 CJK 扩展 U+323B0.. 一段就 4,298 个）。[`ALNUM_HOLES`] / [`MARK_HOLES`] 把这份差录成数据，
//!   补完之后 `py_isalnum` 与 `is_mark` 对基准表**双向 0 反例**；
//! - 用 `char::is_alphanumeric()` 近似则是**单向**多留 14,343 个码点（python 侧 0 个）：其中 12,848 个
//!   在两张表里都还没分配，另有 1,495 个来自 `Alphabetic ⊇ Other_Alphabetic`（Mn 927 / Mc 438 /
//!   So 130）——后面这条是定义差，升级表版本追不平。数与构成由
//!   [`std_isalnum_diverges_from_python_one_way`] 钉住，方向性由 [`override_table_is_one_directional`] 钉住。
//!
//! 本仓真实树 113 个 md、2,005 个不同码点里没有一个落进那 34 段（实测），所以覆盖表此刻是**保险**
//! 而不是补漏：它防的是将来有人拿 17.0 新字写标题。那时不补表只会多报红（把能点的锚点判死），
//! 不会假绿——这正是 D58 那类「链接看着在、点开是 404」里比较轻的一侧。
//!
//! 版本要写清：`unicode_general_category::UNICODE_VERSION` 实测 16.0.0，会进 `--facts` 的 `UNICODE`
//! 行；而 CPython 的 `unicodedata.unidata_version` 随解释器变（本机 3.15.2 = 17.0.0，CI runner 自带
//! 3.12 = 15.0），所以那一行是对账时**刻意保留的已知差异行**，comparer 特殊处理。取舍见 D135。
//!
//! 退出码：0 无失效 / 1 有失效 / 2 用法或环境不对。python 版只有 0/1（读盘失败抛栈退 1）；
//! 沿 D130–D132 的立场把「读不到文件」归到 2，环境问题不该和判据失败共用一个码。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::pyscan::{is_py_space, py_read_text_lossy, py_splitlines};
use crate::strip::{find_seq, skip_spaces, starts_with};
use unicode_general_category::{get_general_category, UNICODE_VERSION};

// ── 排除表 ──────────────────────────────────────────────────────────────

/// 目录名命中即整棵子树跳过。查的是**全部祖先**，不是只查最后一段。
const EXCLUDE_DIR_NAMES: [&str; 8] = [
    "target",
    "dist", // 含 crates/web/dist
    "vendor",
    ".workbuddy",
    ".git",
    ".hg",
    ".svn",
    "node_modules",
];

/// 以这些前缀开头的目录也跳过（out-full / out-gate-* 等批次产物）。
const EXCLUDE_DIR_PREFIXES: [&str; 1] = ["out-"];

/// 按仓库相对路径前缀排除的目录。
///
/// 目录侧补了尾斜杠（`rel_dir + "/"` 再 `startswith`），文件侧没补 —— 于是目录 `web/reports`
/// 被排除，同名的**文件** `web/reports` 不被排除。这条不对称是原样，不统一。
const EXCLUDE_REL_PREFIXES: [&str; 2] = ["web/reports/", "web/evidence/"];

/// 这些文件名不当作文档扫描（任何层级都算，按最后一段比）。
const EXCLUDE_FILES: [&str; 1] = ["CHANGELOG.md"];

/// 不算内部链接的 scheme。比较前先 `lower()`，所以 `HTTP://` 也算外链。
const EXTERNAL_SCHEMES: [&str; 8] = [
    "http://",
    "https://",
    "mailto:",
    "tel:",
    "ftp://",
    "data:",
    "javascript:",
    "file:",
];

// ── python 语义的最小件 ────────────────────────────────────────────────

/// `unicodedata.category(ch)`：两字母缩写。crate 的 `abbreviation()` 给的是同一份表。
///
/// `claims.rs` 的 `isalpha` 与 Nd 兜底也调这一条：整 crate 只允许有一处在读 Unicode 类别表。
pub(crate) fn category_abbr(c: char) -> &'static str {
    get_general_category(c).abbreviation()
}

/// `ch.isalnum()`。按码点**类别**判而不是按 Rust 谓词：`①`（No）与`〇`（Nl）在 python 里是
/// 字母数字，`char::is_alphanumeric()` 也给 true，但 `U+0301`（Mn）两边都该是 false。
///
/// `pub(crate)` 是因为 `style.rs` 的 `\w` 判据（`isalnum() or '_'`）也走这一条：
/// `check-style` 的 R1 前后置断言全是 `[\w,.\-]`，另写一份类别判定就是第二张会过期的表。
pub(crate) fn py_isalnum(c: char) -> bool {
    let a = category_abbr(c);
    a.starts_with('L') || a.starts_with('N') || in_holes(&ALNUM_HOLES, c as u32)
}

/// python str 模式里的 `\w`：`isalnum() or '_'`。整 crate 只此一处。
///
/// 三个调用方必须同源：`rxmin` 的 `\w` / `\W` / `\b` / `\B`（D148 新增的那批写法）、
/// `style` 的词边界（`中GB 1` 因此没有词边界）、`boundary` 的 `\b` 后置。它们各自
/// 写一份时不会编译报错，只会在同一个字符上给出两个答案，而错的那一处只会安静地
/// 多报或少报一处。`boundary` 那份原先用的是 `char::is_alphanumeric()`——它比 python
/// 多认一批码点（`U+0345` 这类 Other_Alphabetic 组合标记、`U+208F` 这类符号），
/// 多认即多一次假红，方向与 D148 给 rxmin 定的口径相反。见 D148。
pub(crate) fn py_is_word(c: char) -> bool {
    py_isalnum(c) || c == '_'
}

/// `str.isprintable()`：Cc/Cf/Cs/Co/Cn 与 Zl/Zp 不可打印，Zs 里只有空格可打印。
///
/// 住在这里而不是 `style.rs`（它原先的家）：`py_repr` 要用它，而 `py_repr` 现在有四道门禁在调
/// （style / gate-doc / proxy / audit-sources），`py_repr` 又必须和同源的 `category_abbr` 待在一起。
pub(crate) fn is_py_printable(c: char) -> bool {
    match category_abbr(c) {
        "Cc" | "Cf" | "Cs" | "Co" | "Cn" | "Zl" | "Zp" => false,
        "Zs" => c == ' ',
        _ => true,
    }
}

/// `repr(s)`。引号选择照 CPython：含单引号且不含双引号时用双引号；不可打印字符走
/// `\x` / `\u` / `\U`，非 ASCII 可打印字符**原样输出**（python 3 的 repr 不转义中文）。
///
/// 为什么整 crate 只允许一份：它是「门禁判错时会说什么」的一部分。报错文案里带上 repr，
/// 是为了让两侧的 `--selftest` 在**坏的时候也说一样的话**——`check-audit-sources` 的
/// 「豁免 'xxx' 的理由太短」那条会打印带引号的 `match` 前缀，而前缀里有中文与引号是常态
/// （真实树的 13 条豁免里有全角括号）。各写一份时，简单那份遇到 `\n` 会打出真换行，
/// 对账脚本看到的就成了两行。见 D145 / D149。
pub(crate) fn py_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if is_py_printable(c) => out.push(c),
            c => {
                let cp = c as u32;
                if cp <= 0xff {
                    out.push_str(&format!("\\x{cp:02x}"));
                } else if cp <= 0xffff {
                    out.push_str(&format!("\\u{cp:04x}"));
                } else {
                    out.push_str(&format!("\\U{cp:08x}"));
                }
            }
        }
    }
    out.push(quote);
    out
}

/// `repr(list)`：`['a', 'b']`。空表是 `[]`（python 不留空格）。
pub(crate) fn py_repr_list(items: &[String]) -> String {
    let body: Vec<String> = items.iter().map(|s| py_repr(s)).collect();
    format!("[{}]", body.join(", "))
}

/// `unicodedata.category(ch).startswith("M")`：组合标记（Mn / Mc / Me）。
fn is_mark(c: char) -> bool {
    category_abbr(c).starts_with('M') || in_holes(&MARK_HOLES, c as u32)
}

/// 基准表（CPython 3.15.2 / unicodedata 17.0.0）判为 L\* / N\*，而 crate 表（16.0.0）判为 Cn 的段。
///
/// 逐码点实测：crate 多判 L\*/N\* 的个数是 **0**，python 多判 4,657 个，落在这 26 段里。段全是
/// Unicode 17.0 新增块（Sidetic U+10940.. 计 26、Tolong Siki U+11DB0.. 计 44、Beria Erfe、
/// CJK 扩展 U+323B0.. 计 4,298……），所以这不是「谁的表写错了」，而是**版本差**。
/// 表只往「多保留」一侧加，将来 crate 升到 17.0 后这些行变冗余而不会变错；反过来若有人把它删了，
/// 用含 17.0 新字的标题写的锚点会被判死（假红），`override_table_is_one_directional` 当场红。
const ALNUM_HOLES: [(u32, u32); 26] = [
    (0x088F, 0x088F),
    (0x0C5C, 0x0C5C),
    (0x0CDC, 0x0CDC),
    (0xA7CE, 0xA7CF),
    (0xA7D2, 0xA7D2),
    (0xA7D4, 0xA7D4),
    (0xA7F1, 0xA7F1),
    (0x10940, 0x10959),
    (0x10EC5, 0x10EC7),
    (0x11DB0, 0x11DDB),
    (0x11DE0, 0x11DE9),
    (0x16EA0, 0x16EB8),
    (0x16EBB, 0x16ED3),
    (0x16FF2, 0x16FF6),
    (0x187F8, 0x187FF),
    (0x18D09, 0x18D1E),
    (0x18D80, 0x18DF2),
    (0x1E6C0, 0x1E6DE),
    (0x1E6E0, 0x1E6E2),
    (0x1E6E4, 0x1E6E5),
    (0x1E6E7, 0x1E6ED),
    (0x1E6F0, 0x1E6F4),
    (0x1E6FE, 0x1E6FF),
    (0x2B73A, 0x2B73F),
    (0x2CEA2, 0x2CEAD),
    (0x323B0, 0x33479),
];

/// 同上，但基准表判 M\*（组合标记）而 crate 判 Cn：8 段 42 个码点。
const MARK_HOLES: [(u32, u32); 8] = [
    (0x1ACF, 0x1ADD),
    (0x1AE0, 0x1AEB),
    (0x10EFA, 0x10EFB),
    (0x11B60, 0x11B67),
    (0x1E6E3, 0x1E6E3),
    (0x1E6E6, 0x1E6E6),
    (0x1E6EE, 0x1E6EF),
    (0x1E6F5, 0x1E6F5),
];

/// 升序且不重叠的区间表里查码点。比较子对「整段在 cp 左」给 Less、「整段在右」给 Greater，
/// 所以包含 cp 的那一段必被 `binary_search_by` 直接命中，不需要再看邻居。
fn in_holes(holes: &[(u32, u32)], cp: u32) -> bool {
    holes
        .binary_search_by(|&(lo, hi)| {
            if cp < lo {
                std::cmp::Ordering::Greater
            } else if cp > hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// `str.rstrip()`：按 python 的空白集（含 `\x1c-\x1f`）去掉尾部。
fn py_rtrim(s: &str) -> String {
    let chs: Vec<char> = s.chars().collect();
    let n = chs
        .iter()
        .rposition(|c| !is_py_space(*c))
        .map_or(0, |i| i + 1);
    chs[..n].iter().collect()
}

/// `str.strip()`。
fn py_trim(s: &str) -> String {
    let chs: Vec<char> = s.chars().collect();
    let lo = chs
        .iter()
        .position(|c| !is_py_space(*c))
        .unwrap_or(chs.len());
    let hi = chs
        .iter()
        .rposition(|c| !is_py_space(*c))
        .map_or(lo, |i| i + 1);
    chs[lo..hi.max(lo)].iter().collect()
}

/// `os.path.normpath`（POSIX 分支）：纯词法，不碰文件系统。
///
/// 三条容易写歪的规则（全部为 python 3.15.2 实测，样本见单测）：恰好两个前导斜杠**保留**
/// （POSIX 允许实现定义的双斜杠语义），三个及以上压成一个；`a/..` 得到 `"."` 而不是空串；
/// 根之上的 `..` 直接丢弃（`/..` → `/`）。
fn normpath(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let initial_slashes = if path.starts_with("//") && !path.starts_with("///") {
        2
    } else if path.starts_with('/') {
        1
    } else {
        0
    };
    let mut comps: Vec<&str> = Vec::new();
    for comp in path.split('/') {
        if comp.is_empty() || comp == "." {
            continue;
        }
        let keep = comp != ".."
            || (initial_slashes == 0 && comps.is_empty())
            || comps.last().is_some_and(|last| *last == "..");
        if keep {
            comps.push(comp);
        } else if !comps.is_empty() {
            comps.pop();
        }
    }
    let mut out = "/".repeat(initial_slashes);
    out.push_str(&comps.join("/"));
    if out.is_empty() {
        ".".to_string()
    } else {
        out
    }
}

/// `urllib.parse.unquote`：**只**解 `%XX`，`+` 不解成空格（那是 `unquote_plus` 的语义）。
///
/// 非法 escape 原样留着（`a%2` → `a%2`、`100%` → `100%`），解出来的字节按 UTF-8 以
/// errors="replace" 解码（`%FF` → U+FFFD）。注意解码发生在 normpath **之前**，所以
/// `%2e%2e/x` 会变成 `../x` 再参与折叠，`%2F` 能让一个相对目标变成仓库根相对 —— 照搬。
fn unquote(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let chs: Vec<char> = s.chars().collect();
    let mut buf: Vec<u8> = Vec::with_capacity(s.len());
    let mut i = 0usize;
    while i < chs.len() {
        if chs[i] == '%' && i + 2 < chs.len() {
            let hex: String = chs[i + 1..i + 3].iter().collect();
            if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                buf.push(byte);
                i += 3;
                continue;
            }
        }
        let mut tmp = [0u8; 4];
        buf.extend_from_slice(chs[i].encode_utf8(&mut tmp).as_bytes());
        i += 1;
    }
    // 一处不声称对齐：CPython 的 replace 逐字节补 U+FFFD，`from_utf8_lossy` 按极大非法子序列
    // 补。差异要链接里出现 `%F0%80%80%80` 那种超长序列才可达，真实树零条带 `%` 的目标（实测）。
    String::from_utf8_lossy(&buf).into_owned()
}

/// `PurePosixPath.parent`：本模块里所有路径都是绝对 POSIX 串，父目录就是最后一个 `/` 之前。
fn parent_of(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) => "/",
        Some(i) => &path[..i],
        None => ".",
    }
}

/// `Path / str`：根目录 `/` 拼接不产生 `//`（python 的 pathlib 同理）。
fn join(base: &str, extra: &str) -> String {
    if base.ends_with('/') {
        format!("{base}{extra}")
    } else {
        format!("{base}/{extra}")
    }
}

// ── 手写扫描器：这一族正则没有回溯陷阱的那些 ──────────────────────────

fn find_char(line: &[char], from: usize, c: char) -> Option<usize> {
    (from..line.len()).find(|&i| line[i] == c)
}

/// `^(\s*)(```+|~~~+)`：行首空白之后必须是**同一种**三个及以上的反引号或波浪号。
///
/// 返回（标记字符，标记长度）。`\s*` 缩短没有意义：中间全是空白，缩到哪里都碰不到标记开头。
fn fence_marker(line: &[char]) -> Option<(char, usize)> {
    let at = skip_spaces(line, 0);
    let c = *line.get(at)?;
    if c != '`' && c != '~' {
        return None;
    }
    let len = line[at..].iter().take_while(|x| **x == c).count();
    if len >= 3 {
        Some((c, len))
    } else {
        None
    }
}

/// `^\s{0,3}(#{1,6})\s+(.*?)\s*$` 的 group(2)。
///
/// 四格以上缩进、七格以上 `#` 都**不算**标题（`\s{0,3}` 与 `#{1,6}` 退无可退：退回去只会落在
/// 空白或 `#` 上，而紧随其后必须分别是 `#` 与空白）。`(.*?)\s*$` 等价于「去掉行尾空白」，
/// 因为懒惰组先短后长，最短的那个能让 `\s*` 一路吃到行尾的就是右修剪的结果。
fn atx_heading(line: &[char]) -> Option<Vec<char>> {
    let mut i = 0usize;
    while i < 3 && line.get(i).is_some_and(|c| is_py_space(*c)) {
        i += 1;
    }
    // 能退到这里的只有两种情形：前导空白不超 3 格，或者根本没空白。若前导空白超过 3 格，
    // `i == 3` 而 `line[3]` 仍是空白，下面的 `#+` 计数直接为 0 —— 与 python 同结论。
    let hashes = line[i..].iter().take_while(|c| **c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let after = i + hashes;
    let body = skip_spaces(line, after);
    if body == after {
        return None; // `\s+` 至少一格
    }
    // `(.*?)\s*$`：把行尾空白去掉；全空白时得到空串（python 同结果）。
    let mut n = line.len();
    while n > body && is_py_space(line[n - 1]) {
        n -= 1;
    }
    Some(line[body..n].to_vec())
}

/// `re.sub(r"\s+#+\s*$", "", text)`：去掉行尾的「空格 + 一串 `#` + 空格」。
///
/// 每个起点最多一处可成（匹配必须以 `$` 收尾），所以从左往右找到的第一处就是唯一一处。
/// `\s+` 与 `#+` 都没有退路：缩短任一个都会落在空白 / `#` 上而不是对方要求的字符上。
fn strip_trailing_hashes(text: &[char]) -> Vec<char> {
    for i in 0..text.len() {
        if !is_py_space(text[i]) {
            continue;
        }
        let sp = skip_spaces(text, i);
        let hashes = text[sp..].iter().take_while(|c| **c == '#').count();
        if hashes == 0 {
            continue;
        }
        let rest = sp + hashes;
        if text[rest..].iter().all(|c| is_py_space(*c)) {
            return text[..i].to_vec();
        }
    }
    text.to_vec()
}

/// `^\s{0,3}\[([^\]]+)\]:\s*(\S+)` 的 group(2)（引用定义的目标）。
fn ref_def_target(line: &[char]) -> Option<Vec<char>> {
    let mut i = 0usize;
    while i < 3 && line.get(i).is_some_and(|c| is_py_space(*c)) {
        i += 1;
    }
    if line.get(i) != Some(&'[') {
        return None;
    }
    let close = find_char(line, i + 1, ']')?; // `[^\]]+` 只能停在第一个 `]`，且至少一格
    if close == i + 1 {
        return None;
    }
    if line.get(close + 1) != Some(&':') {
        return None;
    }
    let val = skip_spaces(line, close + 2);
    let end = val + line[val..].iter().take_while(|c| !is_py_space(**c)).count();
    if end == val {
        return None;
    }
    Some(line[val..end].to_vec())
}

/// `(!?)\[([^\]]*)\]\(([^)]*)\)` 一族：一次匹配的区间与两个捕获组。
///
/// `require_bang` 对应 `IMAGE_LINK`（必须以 `!` 开头）。`!?` 的贪心在这里没有分叉：吃了 `!`
/// 之后必须紧跟 `[`，不吃则当前位置是 `!` 而不是 `[`，两条路只有一条能成。
/// `[^\]]*` / `[^)]*` 都排除了自己的结束符，所以「第一个 `]`」「第一个 `)`」是唯一可能。
fn md_link_at(
    line: &[char],
    at: usize,
    require_bang: bool,
) -> Option<(usize, usize, usize, usize, usize)> {
    let mut open = at;
    if line.get(open) == Some(&'!') {
        open += 1;
    } else if require_bang {
        return None;
    }
    if line.get(open) != Some(&'[') {
        return None;
    }
    let close = find_char(line, open + 1, ']')?;
    if line.get(close + 1) != Some(&'(') {
        return None;
    }
    let rparen = find_char(line, close + 2, ')')?;
    Some((rparen + 1, open + 1, close, close + 2, rparen))
}

/// 逐个给出一行里所有 `md_link_at` 匹配（左起、不重叠），`require_bang` 同义。
fn md_links(line: &[char], require_bang: bool) -> Vec<(usize, usize, usize, usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < line.len() {
        match md_link_at(line, i, require_bang) {
            Some(m) => {
                out.push(m);
                i = m.0;
            }
            None => i += 1,
        }
    }
    out
}

/// `<!--.*?-->`（DOTALL）整段换成等长空格。跨行注释因此吞掉换行 —— 见模块头第 2 条。
///
/// `.*?` 懒惰意味着「`<!--` 之后**第一个** `-->`」就是终点，而它至少从 `i+4` 开始（
/// `<!---->` 共 7 字符，内容空）。找不到右界就不是注释，从下一格重找左界。
fn strip_html_comments(text: &[char]) -> Vec<char> {
    let mut out = text.to_vec();
    let mut i = 0usize;
    while let Some(start) = find_seq(text, "<!--", i) {
        let Some(stop) = find_seq(text, "-->", start + 4) else {
            break;
        };
        let end = stop + 3;
        for slot in out.iter_mut().take(end).skip(start) {
            *slot = ' ';
        }
        i = end;
    }
    out
}

/// `(`+)(.+?)\1` 的一次匹配：返回结束下标（不含）。
///
/// 定界符**从长往短**试，每个长度里内容取最短 —— 这正是反向引用回溯的方向，也是本模块最容易
/// 写歪的一处（详见模块头第 1 条与单测）。
fn inline_code_at(line: &[char], at: usize) -> Option<usize> {
    let run = line[at..].iter().take_while(|c| **c == '`').count();
    for n in (1..=run).rev() {
        let mut j = at + n + 1; // 内容至少一个字符
        while j + n <= line.len() {
            if line[j..j + n].iter().all(|c| *c == '`') {
                return Some(j + n);
            }
            j += 1;
        }
    }
    None
}

/// `INLINE_CODE.sub(lambda m: " " * len(m.group(0)), line)`：等长替换，不是删除。
///
/// 长度守恒才保得住同一行里其它列位置；整段（含两侧定界符）一起变空格。
fn strip_inline_code(line: &[char]) -> Vec<char> {
    let mut out = line.to_vec();
    let mut i = 0usize;
    while i < line.len() {
        if line[i] == '`' {
            if let Some(end) = inline_code_at(line, i) {
                for slot in out.iter_mut().take(end).skip(i) {
                    *slot = ' ';
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// `(?:id|name)\s*=\s*["']([^"']+)["']` 的全部 group(1)，在**整篇文本**上扫（含围栏内）。
///
/// 两个坑：① 关键字**没有词边界**，`valid = "x"` 真的会贡献一个叫 `x` 的锚点；② 内容类
/// `[^"']` 同时排除两种引号，所以 `name="a'b"` 取到的是 `a` 而不是 `a'b`。
fn html_anchors(text: &[char]) -> Vec<Vec<char>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < text.len() {
        let kw = if starts_with(&text[i..], "id") {
            2usize
        } else if starts_with(&text[i..], "name") {
            4
        } else {
            i += 1;
            continue;
        };
        let eq = skip_spaces(text, i + kw);
        if text.get(eq) != Some(&'=') {
            i += 1;
            continue;
        }
        let quote = skip_spaces(text, eq + 1);
        if !matches!(text.get(quote), Some('"') | Some('\'')) {
            i += 1;
            continue;
        }
        // 内容 ≥1 个「既不是双引号也不是单引号」的字符，然后紧跟任意一种引号。
        // 右引号紧邻左引号时（`id=""`）不是零长内容而是「根本没匹配」，引擎往后挪一格重找。
        let body = quote + 1;
        if matches!(text.get(body), Some('"') | Some('\'')) {
            i += 1;
            continue;
        }
        let close = match (body..text.len()).find(|&k| text[k] == '"' || text[k] == '\'') {
            Some(k) => k,
            None => {
                i += 1;
                continue;
            }
        };
        out.push(text[body..close].to_vec());
        i = close + 1;
    }
    out
}

// ── slug ───────────────────────────────────────────────────────────────

/// GitHub 标题 slug：去 markdown 装饰、小写、去标点、空格换 `-`、保留中文。
///
/// 近似而非逐字节复刻 GitHub，这条立场抄自原脚本：目标是判定「文档里写的锚点能不能落到某个
/// 标题上」，宁可放过边界写法，也不要把一个真实可点的锚点判死。
fn github_slug(text: &[char]) -> String {
    // `re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", text)`：链接换成它的显示文字。
    let mut delinked: Vec<char> = Vec::with_capacity(text.len());
    let mut i = 0usize;
    while i < text.len() {
        match md_link_at(text, i, false) {
            Some((end, alt_s, alt_e, _, _)) => {
                delinked.extend_from_slice(&text[alt_s..alt_e]);
                i = end;
            }
            None => {
                delinked.push(text[i]);
                i += 1;
            }
        }
    }
    let lowered: String = delinked
        .iter()
        .filter(|c| **c != '`')
        .flat_map(|c| c.to_lowercase())
        .collect();
    let mut kept = String::with_capacity(lowered.len());
    for ch in lowered.chars() {
        if py_isalnum(ch) || is_mark(ch) || matches!(ch, '-' | '_' | ' ') {
            kept.push(ch);
        }
    }
    kept.replace(' ', "-")
}

/// 一个文件里全部可引用的锚点：标题 slug（含 GitHub 的 `-1` 去重后缀）+ 手写 HTML 锚点。
///
/// 去重计数是 `seen[base] += 1` 后拼 `f"{base}-{n}"`，所以第二次出现是 `-1`、第三次是 `-2`。
/// 空 slug 的标题不登记（`if not base: continue`），也不占序号。
fn collect_slugs(text: &[char], lines: &Lines) -> Vec<String> {
    let mut slugs: Vec<String> = Vec::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for (_, line) in lines {
        let Some(raw) = atx_heading(line) else {
            continue;
        };
        let base = github_slug(&strip_trailing_hashes(&raw));
        if base.is_empty() {
            continue;
        }
        match seen.get_mut(&base) {
            Some(n) => {
                *n += 1;
                slugs.push(format!("{base}-{n}"));
            }
            None => {
                seen.insert(base.clone(), 0);
                slugs.push(base);
            }
        }
    }
    for anchor in html_anchors(text) {
        let s: String = anchor.into_iter().collect();
        if !slugs.contains(&s) {
            slugs.push(s);
        }
    }
    slugs
}

// ── 读文件：剥离 + 切行 ────────────────────────────────────────────────

/// 一个文件的可解析行：`(1 基行号, 该行字符)`。围栏里被清空的行仍在表里（占行号）。
type Lines = Vec<(usize, Vec<char>)>;

/// 返回「去注释后的全文」与「可解析行」。围栏代码块整行清空，行内反引号内容清空。
///
/// 顺序不能换：注释剥离在**切行之前**，所以跨行注释会让后面的行号前移（模块头第 2 条）。
fn read_lines(path: &str) -> Result<(Vec<char>, Lines), String> {
    let raw = py_read_text_lossy(Path::new(path)).map_err(|e| format!("{path}：{e}"))?;
    let chs: Vec<char> = raw.chars().collect();
    let stripped: String = strip_html_comments(&chs).into_iter().collect();
    let mut out: Lines = Vec::new();
    let mut fence: Option<char> = None;
    for (idx, raw_line) in py_splitlines(&stripped).into_iter().enumerate() {
        let lineno = idx + 1;
        let line: Vec<char> = raw_line.chars().collect();
        let marker = fence_marker(&line);
        if let Some(open) = fence {
            // 闭合只看字符种类是否相同：``` 开、````` 闭算闭（`startswith(fence)`），长度不必等。
            if marker.is_some_and(|(c, _)| c == open) {
                fence = None;
            }
            out.push((lineno, Vec::new()));
        } else if let Some((c, _)) = marker {
            fence = Some(c);
            out.push((lineno, Vec::new()));
        } else {
            out.push((lineno, strip_inline_code(&line)));
        }
    }
    Ok((stripped.chars().collect(), out))
}

// ── 链接抽取 ───────────────────────────────────────────────────────────

/// `IMAGE_LINK.sub(lambda m: m.group(1) or " ", line)`：图片换成它的 alt 文字，alt 空则换一个空格。
///
/// 先登记图片再抹掉，是为了 `[![alt](img)](target)` 这种嵌套不被整段吃掉外层链接。
fn substitute_images(line: &[char]) -> Vec<char> {
    let mut out: Vec<char> = Vec::with_capacity(line.len());
    let mut i = 0usize;
    while i < line.len() {
        match md_link_at(line, i, true) {
            Some((end, alt_s, alt_e, _, _)) => {
                if alt_e > alt_s {
                    out.extend_from_slice(&line[alt_s..alt_e]);
                } else {
                    out.push(' ');
                }
                i = end;
            }
            None => {
                out.push(line[i]);
                i += 1;
            }
        }
    }
    out
}

/// `_split_target`：去空白 → 尖括号包裹则取内部 → 否则取第一段非空白（`path "title"` 取 path）。
fn split_target(inner: &str) -> String {
    let t = py_trim(inner);
    let chs: Vec<char> = t.chars().collect();
    if chs.len() >= 2 && chs[0] == '<' && chs[chs.len() - 1] == '>' {
        return py_trim(&chs[1..chs.len() - 1].iter().collect::<String>());
    }
    let n = chs.iter().take_while(|c| !is_py_space(**c)).count();
    if n > 0 {
        chs[..n].iter().collect()
    } else {
        t
    }
}

fn push_link(found: &mut Vec<(usize, String)>, lineno: usize, target: String) {
    if target.is_empty() || found.contains(&(lineno, target.clone())) {
        return;
    }
    found.push((lineno, target));
}

/// 一行（去噪后）里的全部链接目标，按出现顺序，同 (行, 目标) 去重。
///
/// 去重是 `not in found` 的**线性查表**，且查的是整张已收集列表：同一行同一目标只记一次，
/// 不同行同一目标各记一次。顺序 = 首次出现顺序（图片先于普通链接、正文先于引用定义）。
fn links_in(lines: &Lines) -> Vec<(usize, String)> {
    let mut found: Vec<(usize, String)> = Vec::new();
    for (lineno, line) in lines {
        if line.is_empty() {
            continue;
        }
        for m in md_links(line, true) {
            let target: String = line[m.3..m.4].iter().collect();
            push_link(&mut found, *lineno, split_target(&target));
        }
        let stripped = substitute_images(line);
        for m in md_links(&stripped, false) {
            let target: String = stripped[m.3..m.4].iter().collect();
            push_link(&mut found, *lineno, split_target(&target));
        }
        if let Some(target) = ref_def_target(line) {
            // 引用定义的目标不过 `_split_target`（原脚本如此：`[id]: path` 的 path 整段拿去用）。
            push_link(&mut found, *lineno, target.into_iter().collect());
        }
    }
    found
}

// ── 目标解析与存在性 ───────────────────────────────────────────────────

/// 把链接拆成（目标路径, 锚点）。外部链接返回 (None, "")。
///
/// 纯锚点在**调用方**就被截走了，这里的 `#` 分支因此是死代码（模块头第 3 条）：留着是因为删它
/// 等于改函数语义，`--facts` 单独暴露解析结果时会走到。
fn resolve_target(root: &str, md_path: &str, target: &str) -> (Option<String>, String) {
    let lowered = target.to_lowercase();
    if EXTERNAL_SCHEMES.iter().any(|s| lowered.starts_with(s)) || lowered.starts_with('#') {
        return (None, String::new());
    }
    if target.contains("://") && !lowered.starts_with('/') {
        // 未列出的 scheme（如 ssh://），不属于仓库内文档链接。
        return (None, String::new());
    }
    let (path_part, has_hash, anchor) = match target.find('#') {
        Some(i) => (&target[..i], true, target[i + 1..].to_string()),
        None => (target, false, String::new()),
    };
    let path_part = match path_part.find('?') {
        Some(i) => &path_part[..i],
        None => path_part,
    };
    if path_part.is_empty() {
        return (
            Some(md_path.to_string()),
            if has_hash { anchor } else { String::new() },
        );
    }
    let decoded = unquote(path_part);
    let dest = if decoded.starts_with('/') {
        join(root, decoded.trim_start_matches('/'))
    } else {
        join(parent_of(md_path), &decoded)
    };
    (
        Some(normpath(&dest)),
        if has_hash { anchor } else { String::new() },
    )
}

/// 大小写敏感的存在性判断。
///
/// macOS 默认文件系统不区分大小写，`docs/decisions.md` 会「存在」但推到 Linux CI 上就是 404。
/// 逐段对照目录项，把这种平台差异提前抓出来 —— 因此**本地全绿不代表两侧对上了**，对账必须另造
/// 一棵「只有 `Docs/README.md` 而链接写 `docs/README.md`」的树。
fn exists_exact(path: &str, root: &str) -> bool {
    if !Path::new(path).exists() {
        return false;
    }
    let rest = match path.strip_prefix(root) {
        Some("") => "",
        Some(r) if r.starts_with('/') => &r[1..],
        // 指向仓库外（`../..`），只能按本机结果放过。
        _ => return true,
    };
    let mut current = root.to_string();
    for part in rest.split('/') {
        if part.is_empty() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&current) else {
            return true;
        };
        let hit = entries
            .flatten()
            .any(|e| e.file_name().to_string_lossy() == *part);
        if !hit {
            return false;
        }
        current = join(&current, part);
    }
    true
}

/// `Path.suffix.lower() == ".md"`：最后一个点之后的部分，无点则为空。
fn suffix_is_md(path: &str) -> bool {
    let name = match path.rfind('/') {
        Some(i) => &path[i + 1..],
        None => path,
    };
    match name.rfind('.') {
        // `Path("a.").suffix` 是 "."（不是空串），所以点号可以在最后一格。
        Some(i) => name[i..].to_lowercase() == ".md",
        None => false,
    }
}

// ── 排除与遍历 ─────────────────────────────────────────────────────────

fn name_excluded(part: &str) -> bool {
    EXCLUDE_DIR_NAMES.contains(&part) || EXCLUDE_DIR_PREFIXES.iter().any(|p| part.starts_with(p))
}

fn is_excluded_file(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    let last = *parts.last().expect("rel 至少有一段");
    if EXCLUDE_FILES.contains(&last) {
        return true;
    }
    if parts[..parts.len() - 1].iter().any(|p| name_excluded(p)) {
        return true;
    }
    EXCLUDE_REL_PREFIXES.iter().any(|p| rel.starts_with(p))
}

fn is_excluded_dir(rel_dir: &str) -> bool {
    if rel_dir.is_empty() {
        return false;
    }
    if rel_dir.split('/').any(name_excluded) {
        return true;
    }
    let with_slash = format!("{rel_dir}/");
    EXCLUDE_REL_PREFIXES
        .iter()
        .any(|p| with_slash.starts_with(p))
}

/// `os.walk` + 三段排除 + 逐层 `sorted`。
///
/// 顺序与「按整条路径排序」不是一回事：os.walk 是**前序深度优先**，同一目录里的文件先于
/// 子目录被列出，所以 `a/z.md` 排在 `a/b/c.md` **之前**。报错顺序最终由 warnings.sort 决定，
/// 但 `--facts` 打的是这里的顺序，所以必须逐字对上（见单测 `walk_order_differs_from_path_sort`）。
///
/// 软链目录要列出来但**不进去**（python 的 os.walk 正是如此：分类用 `is_dir(follow=True)`，
/// 递归前再查 `islink`）。
fn iter_markdown(root: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    walk_md(root, "", &mut out);
    out
}

fn walk_md(dir_abs: &str, rel_dir: &str, out: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(dir_abs) else {
        return;
    };
    let mut dirs: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = join(dir_abs, &name);
        if Path::new(&path).is_dir() {
            dirs.push(name);
        } else {
            files.push(name);
        }
    }
    let mut kept: Vec<String> = dirs
        .into_iter()
        .filter(|d| !is_excluded_dir(format!("{rel_dir}/{d}").trim_matches('/')))
        .collect();
    kept.sort();
    files.sort();
    for name in files {
        if !name.to_lowercase().ends_with(".md") {
            continue;
        }
        let rel = if rel_dir.is_empty() {
            name.clone()
        } else {
            format!("{rel_dir}/{name}")
        };
        if is_excluded_file(&rel) {
            continue;
        }
        out.push((join(dir_abs, &name), rel));
    }
    for d in kept {
        let child_abs = join(dir_abs, &d);
        let is_link = std::fs::symlink_metadata(&child_abs)
            .map(|m| m.is_symlink())
            .unwrap_or(false);
        if is_link {
            continue;
        }
        let child_rel = if rel_dir.is_empty() {
            d.clone()
        } else {
            format!("{rel_dir}/{d}")
        };
        walk_md(&child_abs, &child_rel, out);
    }
}

// ── 判定主体 ───────────────────────────────────────────────────────────

/// 一条链接走到哪一步就停了。`--facts` 靠它区分「判过所以放过」与「根本没读到」。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// 目标为空串（`links_in` 已滤掉，保留是为了让分支显式）。
    Empty,
    /// 目标恰好是 `#`。
    HashOnly,
    /// 外部 scheme 或 `://`。
    External,
    /// 纯锚点（`#x`）。
    PureAnchor,
    /// 目标存在且是 `.md`，锚点要查。
    MdDest,
    /// 目标存在但不是 `.md`（锚点语义由目标自己定，放过）。
    OtherDest,
    /// 目标不存在。
    Missing,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Empty => "empty",
            Kind::HashOnly => "hash",
            Kind::External => "external",
            Kind::PureAnchor => "pure_anchor",
            Kind::MdDest => "md_dest",
            Kind::OtherDest => "other_dest",
            Kind::Missing => "missing",
        }
    }
}

/// 一条链接的全部中间量。
struct Link {
    rel: String,
    lineno: usize,
    target: String,
    kind: Kind,
    /// 解析后的目标，相对仓库根；无目标时是 `-`。
    dest: String,
    anchor: String,
}

struct Warning {
    rel: String,
    lineno: usize,
    target: String,
    reason: String,
}

struct Report {
    files: usize,
    total_links: usize,
    warnings: Vec<Warning>,
    links: Vec<Link>,
    /// slug 缓存的调用顺序与内容（`--facts` 用，证明 slug 层真的算了）。
    slugs: Vec<(String, Vec<String>)>,
}

/// 锚点缓存：绝对路径 → slug 集合，另存一条插入顺序的 (绝对路径, 显示名)。
///
/// 两个口径分开存：`--facts` 打的是显示名（相对仓库根），回表用的是绝对键。只存显示名的话，
/// 一个指向仓库外的 `.md` 目标（`../other/x.md#y`）会被缀成 `/abs:…` 前缀，反查就回不去。
///
/// 存 `Vec` 而不是 python 那样的 `set`：只用来查成员，且 `--facts` 打印前要排序，
/// 列表和集合在这两件事上等价（`collect_slugs` 自己已去重）。
struct SlugCache {
    map: BTreeMap<String, Vec<String>>,
    order: Vec<(String, String)>,
}

impl SlugCache {
    fn of(&mut self, abs: &str, shown: &str) -> Result<&Vec<String>, String> {
        if !self.map.contains_key(abs) {
            let (text, lines) = read_lines(abs)?;
            let slugs = collect_slugs(&text, &lines);
            self.map.insert(abs.to_string(), slugs);
            self.order.push((abs.to_string(), shown.to_string()));
        }
        Ok(&self.map[abs])
    }
}

/// 把 dest 折成「相对仓库根的 POSIX 串」，只给 `--facts` 看；仓库外的目标加前标记出来。
fn dest_shown(dest: &Option<String>, root: &str) -> String {
    match dest {
        None => "-".to_string(),
        Some(d) => match d.strip_prefix(root) {
            Some("") => ".".to_string(),
            Some(r) if r.starts_with('/') => r[1..].to_string(),
            _ => format!("/abs:{d}"),
        },
    }
}

/// 把一条链接的中间量记进对账表。判据与 `--facts` 共用同一次调用，不留第二套口径。
fn record(
    links: &mut Vec<Link>,
    rel: &str,
    lineno: usize,
    target: &str,
    kind: Kind,
    dest: String,
    anchor: String,
) {
    links.push(Link {
        rel: rel.to_string(),
        lineno,
        target: target.to_string(),
        kind,
        dest,
        anchor,
    });
}

/// 扫全仓：逐文件抽链接、逐条判定。
fn check(root: &str) -> Result<Report, String> {
    let files = iter_markdown(root);
    let mut cache = SlugCache {
        map: BTreeMap::new(),
        order: Vec::new(),
    };
    let mut warnings: Vec<Warning> = Vec::new();
    let mut links: Vec<Link> = Vec::new();
    let mut total_links = 0usize;

    for (md_abs, rel) in &files {
        let (_text, lines) = read_lines(md_abs)?;
        for (lineno, target) in links_in(&lines) {
            total_links += 1;
            if target.is_empty() {
                record(
                    &mut links,
                    rel,
                    lineno,
                    &target,
                    Kind::Empty,
                    "-".into(),
                    String::new(),
                );
                continue;
            }
            let lowered = target.to_lowercase();
            if EXTERNAL_SCHEMES.iter().any(|s| lowered.starts_with(s)) {
                record(
                    &mut links,
                    rel,
                    lineno,
                    &target,
                    Kind::External,
                    "-".into(),
                    String::new(),
                );
                continue;
            }
            // 纯锚点必须在这里判：`resolve_target` 对 `#x` 返回 (None, ...)，若先按
            // `dest is None` 跳过，同文件锚点就永远不会被检查 —— 第一版正是如此，
            // 探针 `[x](#nowhere)` 一条都没报。（这句是原脚本的注释，它记的是一次真实漏判。）
            if let Some(only) = target.strip_prefix('#') {
                let shown = dest_shown(&Some(md_abs.clone()), root);
                if only.is_empty() {
                    record(
                        &mut links,
                        rel,
                        lineno,
                        &target,
                        Kind::HashOnly,
                        shown,
                        String::new(),
                    );
                    continue;
                }
                let anchor = unquote(only);
                let slugs = cache.of(md_abs, &shown)?;
                let hit = slugs
                    .iter()
                    .any(|s| s.to_lowercase() == anchor.to_lowercase());
                record(
                    &mut links,
                    rel,
                    lineno,
                    &target,
                    Kind::PureAnchor,
                    shown,
                    anchor.clone(),
                );
                if !hit {
                    warnings.push(Warning {
                        rel: rel.clone(),
                        lineno,
                        target: target.clone(),
                        reason: format!("本文件没有锚点 #{anchor}"),
                    });
                }
                continue;
            }

            let (dest, anchor) = resolve_target(root, md_abs, &target);
            let Some(dest_abs) = dest else {
                // resolve_target 只在「外部 scheme / 未列出的 ://」时返回 None，与上面同源。
                record(
                    &mut links,
                    rel,
                    lineno,
                    &target,
                    Kind::External,
                    "-".into(),
                    anchor,
                );
                continue;
            };
            let shown = dest_shown(&Some(dest_abs.clone()), root);
            if !exists_exact(&dest_abs, root) {
                record(
                    &mut links,
                    rel,
                    lineno,
                    &target,
                    Kind::Missing,
                    shown,
                    anchor.clone(),
                );
                let kind_word = if py_rtrim(&target).ends_with('/') {
                    "目录"
                } else {
                    "文件"
                };
                warnings.push(Warning {
                    rel: rel.clone(),
                    lineno,
                    target: target.clone(),
                    reason: format!("相对路径目标{kind_word}不存在（大小写敏感）"),
                });
                continue;
            }
            if !(suffix_is_md(&dest_abs) && Path::new(&dest_abs).is_file()) {
                record(
                    &mut links,
                    rel,
                    lineno,
                    &target,
                    Kind::OtherDest,
                    shown.clone(),
                    anchor.clone(),
                );
                // 非 .md 目标上的 #anchor 语义由目标文件自己决定，无法离线判定，放过。
                continue;
            }
            record(
                &mut links,
                rel,
                lineno,
                &target,
                Kind::MdDest,
                shown.clone(),
                anchor.clone(),
            );
            if anchor.is_empty() {
                continue;
            }
            let slugs = cache.of(&dest_abs, &shown)?;
            let want = unquote(&anchor).to_lowercase();
            if !slugs.iter().any(|s| s.to_lowercase() == want) {
                warnings.push(Warning {
                    rel: rel.clone(),
                    lineno,
                    target: target.clone(),
                    reason: format!("目标文件里没有锚点 #{anchor}"),
                });
            }
        }
    }

    warnings.sort_by(|a, b| (&a.rel, a.lineno, &a.target).cmp(&(&b.rel, b.lineno, &b.target)));
    let mut slugs: Vec<(String, Vec<String>)> = Vec::new();
    for (abs, shown) in &cache.order {
        let mut list = cache.map[abs].clone();
        list.sort();
        slugs.push((shown.clone(), list));
    }
    Ok(Report {
        files: files.len(),
        total_links,
        warnings,
        links,
        slugs,
    })
}

// ── 对账面 ───────────────────────────────────────────────────────────

/// 逐条链接打印「判到哪一步、解析成了什么」，外加每个被算过锚点的文件的全部 slug。
///
/// 为什么必须打这些：真实树判定是 `0 条失效`，而「0 条失效」和「一条链都没读到」「锚点层根本没
/// 跑」给出同一个退出码。只有这张表能区分那三种情况（模块头）。四段各自独立成行，所以
/// 对账脚本可以逐段 diff，不必整表比对。
///
/// `UNICODE` 那一行是**故意留下的一条已知差异**：crate 编进去的是 Unicode 16.0.0 的表，
/// python 侧 `unicodedata.unidata_version` 随解释器变（本机 17.0.0，CI runner 自带 3.12 = 15.0）。
/// 对账脚本比其余各行，这一行单独核对「版本确实被打印」。
fn facts(report: &Report) -> u8 {
    let (major, minor, micro) = UNICODE_VERSION;
    println!("UNICODE\t{major}.{minor}.{micro}");
    println!(
        "SUMMARY\t{}\t{}\t{}",
        report.files,
        report.total_links,
        report.warnings.len()
    );
    for l in &report.links {
        println!(
            "LINK\t{}\t{}\t{}\t{}\t{}\t{}",
            l.rel,
            l.lineno,
            l.kind.as_str(),
            l.target,
            l.dest,
            l.anchor
        );
    }
    for (shown, list) in &report.slugs {
        for s in list {
            println!("SLUG\t{shown}\t{s}");
        }
    }
    for w in &report.warnings {
        println!("WARN\t{}\t{}\t{}\t{}", w.rel, w.lineno, w.target, w.reason);
    }
    0
}

// ── 自测：剥离器与判定链都要能被判死 ──────────────────────────────────────

/// 样本树由 `.workbuddy/links-selftree.py` 造出来、用**原** `scripts/check-links.py` 跑出真值，
/// 期望表抄的是那次实测（`共查 9 个文件，41 条链接，17 条失效`）。这里不写「我以为会报」的行。
///
/// 样本树刻意放在**一个**目录里一次判完：17 条报错逐字对上，比 17 条「某处该红」更强——
/// 多一条、少一条、行号错一格都会红。反过放的 24 条（外链 / 围栏 / 行内码 / 存在的锚点 /
/// 被排除的目录 / 两张覆盖段里的码点）也同时被这张表钉住：判据写松了就会多出条目。
fn selftest() -> u8 {
    let root = crate::TempDir::new("links");
    let dir = root.path.to_string_lossy().into_owned();
    let mut fails: Vec<String> = Vec::new();

    root.write(
        "index.md",
        r#"# 顶层

[缺文件](docs/nope.md)
[缺目录](docs/nodir/)
[本文件锚点缺](#ghost)
[本文件锚点在](#顶层)
[去重首现](#dupe)
[去重命中](#dupe-1)
[去重越界](#dupe-2)
[外链不算](https://example.invalid/deep.md)
[空锚点](#)
[大写名对](Upper/UPPER.md)
[大小写错](upper/UPPER.md)
[后缀大写](Upper/MIXED.MD)
[后缀大写锚点在](Upper/MIXED.MD#大写后缀)
[后缀大写锚点缺](Upper/MIXED.MD#ghost)
[尖括号](<sp ace.md>)
[同目标同行](docs/real.md) 和 [同目标同行](docs/real.md)
[未列出scheme](ssh://host/x.md)
[目录存在](docs/)
[百分号转义回本仓](docs/%2E%2E/index.md)
[图片嵌套![alt](pic.png)](docs/real.md)

# Dupe
# Dupe
"#,
    );
    root.write(
        "docs/real.md",
        r#"# 真页

[相对回到顶层](../index.md)
[锚点存在](../index.md#顶层)
[锚点大小写](../index.md#TOP层)
[锚点缺](../index.md#nope)
[带查询的锚点在](../index.md?x=1#顶层)
[带查询的锚点缺](../index.md?x=1#nope)
[非md锚点放过](../pic.png#frag)
"#,
    );
    root.write(
        "docs/stripping.md",
        r#"# 剥离

```md
[围栏里不算](dead-in-fence.md)
```

[行内不算](`dead-inline.md`)

[四反引号包两](````dead-back.md```)

[围栏后活链](dead-after-fence.md)
"#,
    );
    // 跨行注释整段变空格、连 `\n` 一起吞：于是物理第 8 行的死链报在**第 6 行**。
    // 这一条是「行号是塌缩后的坐标」的现场证据（模块头第 2 条）。
    root.write(
        "docs/comment-collapse.md",
        r#"# 注释吞行

<!--
# 被吞掉的标题
-->

[吞掉的标题](#被吞掉的标题)
[跨行注释后的死链](dead-after-comment.md)
"#,
    );
    // 空 slug 的标题（`# ？。！` 全被丢掉）**不占**去重序号：第三次 `# X` 是 `x-1` 而不是 `x-2`。
    root.write(
        "docs/dupes.md",
        r#"# 去 重

# 去 重

# 去 重

# X

# ？。！

# X

[第三次带序号](#去-重-2)
[捏造的序号](#去-重-)
[空slug不占序号](#x-1)
[空slug多占了一格](#x-2)
"#,
    );
    // 覆盖表的牙：标题里各放一个「基准表判 L*/M*、crate 表判 Cn」的码点（U+323B0 在
    // `ALNUM_HOLES`，U+1ACF 在 `MARK_HOLES`）。把两张表删掉，这两个字符会从 slug 里掉出去，
    // 下面两条「保留」当场变成「没有锚点」。
    //
    // 第三条 U+208F 是反方向的牙：两张表与基准 python 都当它不存在（Cn），而
    // `char::is_alphanumeric()` 说它是字母数字——有人把整层换成 std 谓词时，只有这条会红。
    let ln = "\u{323B0}"; // 𲎰：基准表 Lo，crate 16.0 未分配
    let mk = "\u{1ACF}"; // ᫏：基准表 Mn，crate 16.0 未分配
    let cn = "\u{208F}"; // 两侧都是 Cn，但 std 谓词认它
    root.write(
        "docs/holes.md",
        &format!(
            "# 甲{ln}乙\n\n# 丙{mk}丁\n\n# 戊{cn}己\n\n[ALNUM 表里的字保留](#甲{ln}乙)\n[少一个字符就找不到](#甲乙)\n[MARK 表里的字保留](#丙{mk}丁)\n[组合标记被丢弃](#丙丁)\n[未分配字符不进 slug](#戊己)\n[未分配字符被 std 留下](#戊{cn}己)\n"
        ),
    );
    root.write("Upper/UPPER.md", "# 大写名里的页\n");
    root.write("Upper/MIXED.MD", "# 大写后缀\n");
    root.write("sp ace.md", "# 空格名\n");
    root.write("pic.png", "not really a png\n");
    // 六道排除，每份塞一条死链：漏掉任何一道，期望表就会多出行来。
    root.write("CHANGELOG.md", "[漏排除就报](dead-changelog.md)\n");
    root.write("target/x.md", "[漏排除就报](dead-target.md)\n");
    root.write("vendor/z.md", "[漏排除就报](dead-vendor.md)\n");
    root.write("out-fake/x.md", "[漏排除就报](dead-out.md)\n");
    root.write("web/reports/y.md", "[漏排除就报](dead-reports.md)\n");
    root.write("web/evidence/z.md", "[漏排除就报](dead-evidence.md)\n");

    let report = match check(&dir) {
        Ok(r) => r,
        Err(e) => {
            println!("FAIL 临时树读不了：{e}");
            return 1;
        }
    };
    let got: Vec<String> = report
        .warnings
        .iter()
        .map(|w| format!("{}:{}  {} → {}", w.rel, w.lineno, w.target, w.reason))
        .collect();
    if got != EXPECTED_SELFTREE.to_vec() {
        fails.push(format!(
            "报错清单和实测基线不一致：期望 {} 条，实际 {} 条",
            EXPECTED_SELFTREE.len(),
            got.len()
        ));
        for want in EXPECTED_SELFTREE {
            if !got.iter().any(|g| g == want) {
                fails.push(format!("  缺：{want}"));
            }
        }
        for g in &got {
            if !EXPECTED_SELFTREE.iter().any(|want| want == g) {
                fails.push(format!("  多：{g}"));
            }
        }
    }
    if (report.files, report.total_links) != (9, 41) {
        fails.push(format!(
            "计数不对（期望 9 个文件 / 41 条链接）：实际 {} / {}",
            report.files, report.total_links
        ));
    }

    // 空树：`check` 自己给 0/0/0，「一个 .md 都没有」那条更红的判定住在 [`cli`] 里（见那里）。
    let empty = crate::TempDir::new("links-empty");
    let empty = check(&empty.path.to_string_lossy()).expect("空临时树应当可读");
    if !(empty.files == 0 && empty.total_links == 0 && empty.warnings.is_empty()) {
        fails.push("空目录里凭空判出了文件或链接".to_string());
    }

    if !fails.is_empty() {
        for f in &fails {
            println!("FAIL {f}");
        }
        println!("自测失败：{} 条不对", fails.len());
        return 1;
    }
    println!(
        "OK 死链自检通过：{} 条报错逐字对上，{} 条反例没误报",
        got.len(),
        report.total_links - got.len()
    );
    0
}

/// 上面那棵样本树的真值，来自原 python 实现的实测输出（顺序 = 它 `warnings.sort` 之后的顺序）。
const EXPECTED_SELFTREE: [&str; 17] = [
    "docs/comment-collapse.md:5  #被吞掉的标题 → 本文件没有锚点 #被吞掉的标题",
    "docs/comment-collapse.md:6  dead-after-comment.md → 相对路径目标文件不存在（大小写敏感）",
    "docs/dupes.md:14  #去-重- → 本文件没有锚点 #去-重-",
    "docs/dupes.md:16  #x-2 → 本文件没有锚点 #x-2",
    "docs/holes.md:8  #甲乙 → 本文件没有锚点 #甲乙",
    "docs/holes.md:10  #丙丁 → 本文件没有锚点 #丙丁",
    "docs/holes.md:12  #戊\u{208f}己 → 本文件没有锚点 #戊\u{208f}己",
    "docs/real.md:5  ../index.md#TOP层 → 目标文件里没有锚点 #TOP层",
    "docs/real.md:6  ../index.md#nope → 目标文件里没有锚点 #nope",
    "docs/real.md:8  ../index.md?x=1#nope → 目标文件里没有锚点 #nope",
    "docs/stripping.md:11  dead-after-fence.md → 相对路径目标文件不存在（大小写敏感）",
    "index.md:3  docs/nope.md → 相对路径目标文件不存在（大小写敏感）",
    "index.md:4  docs/nodir/ → 相对路径目标目录不存在（大小写敏感）",
    "index.md:5  #ghost → 本文件没有锚点 #ghost",
    "index.md:9  #dupe-2 → 本文件没有锚点 #dupe-2",
    "index.md:13  upper/UPPER.md → 相对路径目标文件不存在（大小写敏感）",
    "index.md:16  Upper/MIXED.MD#ghost → 目标文件里没有锚点 #ghost",
];

// ── 命令行 ───────────────────────────────────────────────────────────

/// `Path(root).resolve()`。
///
/// python 的 `resolve()` 是 `strict=False`：路径不存在也照样返回一个绝对路径。Rust 的
/// `canonicalize` 会失败，所以失败时退回词法补全 —— 目的不是「更宽容」，而是让根目录写错时
/// 报出的是「一个 .md 都没找到」，而不是「这个路径不存在」这种把判据和环境混在一起的话。
pub(crate) fn resolve_root(raw: &Path) -> String {
    if let Ok(p) = raw.canonicalize() {
        return p.to_string_lossy().into_owned();
    }
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(raw)
    };
    normpath(&joined.to_string_lossy())
}

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest", "facts"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{err}\n  assay-gates check-links [--root <仓库根>] [--selftest] [--facts]");
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let given = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let root = resolve_root(&given);
    let report = match check(&root) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("  读不了：{e}");
            return 2;
        }
    };
    if report.files == 0 {
        // 一处**刻意比原脚本更红**的地方：python 在根目录写错时打「共查 0 个文件」退 0，
        // 一条没读到的死链门禁和一条读错仓库的死链门禁共用一个「通过」，正是 #281 那类事故
        // 的形状。判据没变严，变的只是「环境不对」不再冒充「检查通过」（D130–D132 同一立场）。
        eprintln!("一个 .md 都没找到（root={root}）：--root 写错了，还是文档全在排除表里？");
        eprintln!("共查 0 个文件，0 条链接，0 条失效");
        return 2;
    }
    if parsed.has("facts") {
        return facts(&report);
    }
    for w in &report.warnings {
        println!("{}:{}  {} → {}", w.rel, w.lineno, w.target, w.reason);
    }
    println!(
        "共查 {} 个文件，{} 条链接，{} 条失效",
        report.files,
        report.total_links,
        report.warnings.len()
    );
    if report.warnings.is_empty() {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    /// 下面每一张表的期望值都是拿原 python 实现跑出来的（`.workbuddy/links-probe2.py` 与
    /// 同批的补充探测），不是从正则「读出来的应该」。
    #[test]
    fn normpath_follows_posix_lexical_rules() {
        for (input, want) in [
            ("", "."),
            (".", "."),
            ("..", ".."),
            ("/", "/"),
            ("//", "//"), // 恰好两个前导斜杠保留
            ("///", "/"), // 三个以上压成一个
            ("//a/b", "//a/b"),
            ("///a/b", "/a/b"),
            ("/..", "/"),  // 根之上的 .. 直接丢
            ("a/..", "."), // 不是空串
            ("a//b", "a/b"),
            ("a/./b/", "a/b"),
            ("../a", "../a"),
            ("a/../b", "b"),
            ("../..", "../.."),
            ("a/b/../..", "."),
            ("/a/../..", "/"),
            ("a/b/c/..", "a/b"),
            ("..//..", "../.."),
        ] {
            assert_eq!(normpath(input), want, "normpath({input:?})");
        }
    }

    #[test]
    fn unquote_decodes_only_percent_pairs() {
        for (input, want) in [
            ("a%20b", "a b"),
            ("a%zzb", "a%zzb"), // 非法 hex 原样
            ("a%2", "a%2"),     // 尾部残缺原样
            ("%", "%"),
            ("%%", "%%"),
            ("%c3%a9", "é"),
            ("%C3%A9", "é"),
            ("a+b", "a+b"), // 不是 unquote_plus：+ 不解成空格
            ("%41%42", "AB"),
            ("x%y%z", "x%y%z"),
            ("100%", "100%"),
            ("%2e", "."),
            ("%2f", "/"),
            ("..%2f", "../"),
            ("%%%41", "%%A"),
        ] {
            assert_eq!(unquote(input), want, "unquote({input:?})");
        }
        // 坏字节换成 U+FFFD（errors="replace"），且残缺序列只换一个。
        assert_eq!(unquote("%FF").chars().count(), 1);
        assert_eq!(unquote("%FF"), "\u{FFFD}");
        assert_eq!(unquote("%e4%b8"), "\u{FFFD}");
        assert_eq!(unquote("%f0%9f%a6%b3"), "\u{1F9B3}");
    }

    #[test]
    fn trailing_hashes_need_a_leading_space() {
        for (input, want) in [
            ("标题 ###", "标题"),
            ("标题# ###", "标题#"), // 紧贴的那个 # 不算装饰
            ("标题 #", "标题"),
            ("标题###", "标题###"),
            ("a  ###  ", "a"),
            ("标题 ##  x", "标题 ##  x"), // 不在行尾就不动
            (" ###", ""),
            ("标题\t###", "标题"), // 制表符也算 \s
            ("####", "####"),      // 没有前导空白
        ] {
            let got: String = strip_trailing_hashes(&chars(input)).into_iter().collect();
            assert_eq!(got, want, "strip({input:?})");
        }
    }

    #[test]
    fn heading_bounds_are_three_indent_and_six_hashes() {
        for (input, want) in [
            ("# a", Some("a")),
            ("   # a", Some("a")),
            ("    # a", None),   // 四格缩进是代码块
            ("####### a", None), // 七个 # 不是标题
            ("###### a", Some("a")),
            ("#", None),        // 没有内容也没有空白
            ("#   ", Some("")), // 只有空白：匹配，正文是空串
            ("# a  b  ", Some("a  b")),
            ("#  x ###", Some("x ###")), // 尾部装饰由 strip_trailing_hashes 处理，不在这里
            ("#\u{a0}a", Some("a")),     // NBSP 是 \s
            ("#\u{2028}a", Some("a")),   // 行分隔符也是 \s
        ] {
            let got = atx_heading(&chars(input)).map(|v| v.into_iter().collect::<String>());
            assert_eq!(got, want.map(str::to_string), "atx({input:?})");
        }
    }

    #[test]
    fn html_anchor_keyword_has_no_word_boundary() {
        for (input, want) in [
            ("valid = \"x\"", vec!["x"]), // 反直觉的一条：valid 里的 id 也算
            ("<a id=\"q\">", vec!["q"]),
            ("<a id=\"a b\">", vec!["a b"]),
            ("data-name=\"d\"", vec!["d"]),
            ("<a id=\"\">", Vec::<&str>::new()), // 空内容不是匹配
            ("identifier=\"i\"", Vec::<&str>::new()),
            ("<a id=\"x\" name=\"y\">", vec!["x", "y"]),
            ("name=\"a'b\"", vec!["a"]), // 内容类同时排除两种引号
            ("id =\"z\"", vec!["z"]),
            ("id= \"w\"", vec!["w"]),
        ] {
            let got: Vec<String> = html_anchors(&chars(input))
                .into_iter()
                .map(|v| v.into_iter().collect())
                .collect();
            let want: Vec<String> = want.iter().map(|s| s.to_string()).collect();
            assert_eq!(got, want, "anchors({input:?})");
        }
    }

    /// 模块头第 1 条：定界符**从长往短**退，每个长度内内容取最短。
    #[test]
    fn inline_code_backtracks_the_delimiter_first() {
        for (input, want) in [
            ("```a``", Some(6usize)), // 三开二闭 → 退化成两定界，整段吃光
            ("``a`", Some(4)),
            ("`a`", Some(3)),
            ("````b```", Some(8)),
            ("a`b`c``d", Some(4)), // 左起第一个反引号成对，后面的 `` 不再单独成段
            ("``", None),          // 两个反引号凑不出「定界 + 内容 + 定界」
            ("`", None),
        ] {
            let line = chars(input);
            let at = line.iter().position(|c| *c == '`');
            let got = at.and_then(|i| inline_code_at(&line, i));
            assert_eq!(got, want, "inline({input:?})");
        }
        // 等长替换：整段（含两侧定界符）换成同个数空格，长度守恒才保得住同一行其它列的坐标。
        let stripped: String = strip_inline_code(&chars("x `y` z")).into_iter().collect();
        assert_eq!(stripped, "x     z");
        assert_eq!(stripped.chars().count(), "x `y` z".chars().count());
    }

    #[test]
    fn fence_marker_needs_three_of_a_kind() {
        for (input, want) in [
            ("```", Some(('`', 3usize))),
            (" ```md", Some(('`', 3))),
            ("````", Some(('`', 4))),
            ("~~~", Some(('~', 3))),
            ("  ~", None),
            ("``", None),
            ("````` ", Some(('`', 5))),
        ] {
            assert_eq!(fence_marker(&chars(input)), want, "fence({input:?})");
        }
    }

    #[test]
    fn fence_closing_only_checks_the_marker_char() {
        // 闭合条件是 `group(2).startswith(fence)`，而 fence 固定是三个同种字符：于是 ``` 开、
        // ````` 闭算闭（长度不必相等），但 ~~~ **关不掉** ``` 的围栏。
        let dir = crate::TempDir::new("links-fence");
        dir.write(
            "a.md",
            "# T\n\n```\n[x](dead-in.md)\n~~~\n[y](still-in.md)\n`````\n[z](after.md)\n",
        );
        let got = check(&dir.path.to_string_lossy()).expect("临时树应当可读");
        let dead: Vec<&str> = got.warnings.iter().map(|w| w.target.as_str()).collect();
        assert_eq!(dead, ["after.md"]);
    }

    #[test]
    fn ref_def_target_shape() {
        for (input, want) in [
            ("[a]: b.md", Some("b.md")),
            ("   [a]:   b.md ", Some("b.md")),
            ("[ ]: b.md", Some("b.md")), // `[^\]]+` 允许全是空格
            ("[]: b.md", None),
            ("[a]:b.md", Some("b.md")), // \s* 可以是零
            ("[a] : b.md", None),
            ("    [a]: b.md", None), // 四格缩进不是定义
        ] {
            let got = ref_def_target(&chars(input)).map(|v| v.into_iter().collect::<String>());
            assert_eq!(got, want.map(str::to_string), "refdef({input:?})");
        }
    }

    #[test]
    fn inline_link_takes_the_first_bracket_pair() {
        for (input, want) in [
            ("[a](b)", vec![("", "a", "b")]),
            ("![a](b)", vec![("!", "a", "b")]),
            ("[a](", Vec::<(&str, &str, &str)>::new()),
            ("[a](b))", vec![("", "a", "b")]), // 第一个 ) 就是终点
            ("[]()", vec![("", "", "")]),
            ("[a](b c)", vec![("", "a", "b c")]),
            ("[![x](i)](t)", vec![("", "![x", "i")]), // 所以图片必须先登记再抹掉
        ] {
            let line = chars(input);
            let got: Vec<(String, String, String)> = md_links(&line, false)
                .into_iter()
                .map(|m| {
                    // `!` 在 `[` 前一格（m.1 是 alt 起点，alt 前面是 `[`）。
                    (
                        if m.1 >= 2 && line[m.1 - 2] == '!' {
                            "!".to_string()
                        } else {
                            String::new()
                        },
                        line[m.1..m.2].iter().collect(),
                        line[m.3..m.4].iter().collect(),
                    )
                })
                .collect();
            let wantv: Vec<(String, String, String)> = want
                .iter()
                .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
                .collect();
            assert_eq!(got, wantv, "links({input:?})");
        }
    }

    #[test]
    fn slug_keeps_marks_numbers_and_drops_punctuation() {
        // 每一格都是原 python `github_slug` 的实测值（见 D135：Mn 那一格就是引依赖的理由）。
        for (input, want) in [
            ("aB é", "ab-é"),
            ("！！空", "空"),
            ("a  b", "a--b"),               // 空格全部变 -，不折叠
            ("防\u{301}雾", "防\u{301}雾"), // 组合标记保留
            ("\u{2460}号", "\u{2460}号"),   // No（带圈数字）算 alnum
            ("\u{3007}圈", "\u{3007}圈"),   // Nl（〇）算 alnum
            ("v2.0 & 3.0", "v20--30"),
            ("[链接](x.md)", "链接"), // 先去 markdown 装饰
            ("`码`", "码"),
        ] {
            assert_eq!(github_slug(&chars(input)), want, "slug({input:?})");
        }
    }

    /// 把 `py_isalnum` 换成 `char::is_alphanumeric()` 会悄悄改掉多少个码点？
    ///
    /// 计数由本测试实测得到，钉在这里是为了让「换成 std 谓词」这一改动当场红，而不是只留一条
    /// 「不完全等价」的注释。**方向是单向的**：std 多留 14,343 个码点，python 侧一个都不多留。
    /// 少留才会漏判，多留照样是错的——slug 变长，文档里按惯例写的锚点对不上，报的是假红。
    ///
    /// 构成两条，哪条都消不掉：
    /// - 12,848 个在 crate(16.0) 与基准 python(17.0) 里**都是未分配**，只有 std 的表认它们是字母；
    /// - 1,495 个是定义差：`Alphabetic` 含 Other_Alphabetic，于是 Mn 927 / Mc 438 / So 130 被算成
    ///   字母数字。标记那一半会被 `is_mark` 分支吸收，So 那 130 个才是保留集上的净差。
    ///
    /// 第二条来自「Alphabetic ≠ 通用类别 L∪N」本身，升级表版本追不平。rustc 换 Unicode 版本时
    /// 这组数会变（`rust-toolchain.toml` 钉着版本），红了就重测，不许顺手改大数。
    #[test]
    fn std_isalnum_diverges_from_python_one_way() {
        let mut only_rust = 0usize; // std 说字母数字、基准表不说 → 近似多留（slug 变长）
        let mut only_python = 0usize; // 反之 → 近似丢字符（会漏判）
        let mut hist: BTreeMap<&'static str, usize> = BTreeMap::new();
        for cp in 0..=0x10_FFFF_u32 {
            let Some(c) = char::from_u32(cp) else {
                continue;
            };
            if c.is_alphanumeric() && !py_isalnum(c) {
                only_rust += 1;
                *hist.entry(category_abbr(c)).or_default() += 1;
            } else if py_isalnum(c) && !c.is_alphanumeric() {
                only_python += 1;
            }
        }
        assert_eq!(only_rust, 14343);
        assert_eq!(only_python, 0);
        assert_eq!(hist.get("Cn"), Some(&12848));
        assert_eq!(hist.get("Mn"), Some(&927));
        assert_eq!(hist.get("Mc"), Some(&438));
        assert_eq!(hist.get("So"), Some(&130));
        // 未分配但 std 认字母的样本：近似会把它们留在 slug 里。
        assert!(!py_isalnum('\u{208f}'));
        assert!('\u{208f}'.is_alphanumeric());
        // 而「类别首字母 ∈ LN 加覆盖表」与基准 python 的 isalnum 全码点双向 0 反例。
        assert!(!py_isalnum('\u{301}'));
        assert!(!'\u{301}'.is_alphanumeric());
    }

    #[test]
    fn suffix_lowering_decides_md() {
        for (input, want) in [
            ("a.md", true),
            ("a.MD", true),
            ("a.b.md", true),
            ("a.", false),
            ("a", false),
            (".mdfile", false), // 前导点不算后缀（python 给 ""）
            ("x.Md", true),
        ] {
            assert_eq!(suffix_is_md(input), want, "suffix({input:?})");
        }
    }

    #[test]
    fn split_target_handles_angle_brackets_and_titles() {
        // 每一格都是原 `_split_target` 的实测值（不是「markdown 应该怎么解」）。
        for (input, want) in [
            ("a.md", "a.md"),
            ("  a.md  ", "a.md"),
            ("a.md \"标题\"", "a.md"),
            ("<a b.md>", "a b.md"),
            ("<a b.md> \"t\"", "<a"), // 不以 > 收尾 → 走 `^(\S+)` → 尖括号本身进了结果
            ("<>", ""),
            ("<a>", "a"),
            (" ", ""),
        ] {
            assert_eq!(split_target(input), want, "split({input:?})");
        }
    }

    #[test]
    fn resolve_target_shapes_are_measured() {
        let root = "/repo";
        let md = "/repo/docs/a.md";
        for (target, want_dest, want_anchor) in [
            ("b.md", "/repo/docs/b.md", ""),
            ("../b.md", "/repo/b.md", ""),
            ("/x.md", "/repo/x.md", ""),
            ("///x.md", "/repo/x.md", ""), // 三个斜杠当根相对（lstrip）
            // 尾斜杠是 normpath 在**目标自身**上去掉的；父目录仍是 md 所在目录，不是 root。
            ("docs/", "/repo/docs/docs", ""),
            ("b.md#frag", "/repo/docs/b.md", "frag"),
            ("b.md?x=1#frag", "/repo/docs/b.md", "frag"),
            // 解码在 normpath **之前**，所以 `%2E%2E` 是真 `..`：跳一段到 /repo，两段就出仓库。
            ("%2E%2E/out.md", "/repo/out.md", ""),
            ("a%20b.md", "/repo/docs/a b.md", ""),
            ("https://x/y.md", "-", ""),
            ("ssh://x/y.md", "-", ""),
            ("#frag", "-", ""),
        ] {
            let (dest, anchor) = resolve_target(root, md, target);
            let shown = match &dest {
                Some(d) => d.clone(),
                None => "-".to_string(),
            };
            assert_eq!(shown, want_dest, "resolve({target:?})");
            assert_eq!(anchor, want_anchor, "anchor({target:?})");
        }
        // 空 path_part（`#` 之外只有 `?a=1` 这种）指回本文件；这一格在 check 里是死路，
        // 但函数语义要留住（模块头第 3 条），所以在这里钉住而不是删掉。
        let (dest, anchor) = resolve_target(root, md, "?q=1");
        assert_eq!(dest.as_deref(), Some(md));
        assert_eq!(anchor, "");
    }

    #[test]
    fn dest_shown_marks_outside_and_root() {
        assert_eq!(dest_shown(&None, "/repo"), "-");
        assert_eq!(dest_shown(&Some("/repo".to_string()), "/repo"), ".");
        assert_eq!(dest_shown(&Some("/repo/a.md".to_string()), "/repo"), "a.md");
        // 前缀相同但不是子目录：不能折成相对名（`strip_prefix` 是字符串级的，这里补上斜杠判据）。
        assert_eq!(
            dest_shown(&Some("/repo2/a.md".to_string()), "/repo"),
            "/abs:/repo2/a.md"
        );
    }

    #[test]
    fn empty_slug_heading_does_not_consume_the_counter() {
        // 全符号标题 slug 为空 → 不登记也不占序号：`# X` 第二次是 `x-1`。
        let dir = crate::TempDir::new("links-slug");
        dir.write("a.md", "# X\n\n# ？。！\n\n# X\n\n<a id=\"手写的\">\n");
        let (text, lines) = read_lines(&dir.join("a.md").to_string_lossy()).expect("应当读得到");
        let mut got = collect_slugs(&text, &lines);
        got.sort();
        assert_eq!(got, ["x", "x-1", "手写的"]);
    }

    #[test]
    fn comments_swallow_newlines_and_shift_line_numbers() {
        let dir = crate::TempDir::new("links-comment");
        dir.write("a.md", "<!--\n[x](dead.md)\n-->\n[y](dead2.md)\n");
        let got = check(&dir.path.to_string_lossy()).expect("临时树应当可读");
        // 注释体里的那条整段消失（换成空格后与 `-->` 并成一行）：三行注释占的换行被吞掉，
        // 物理第 4 行从此住在**第 2 行**上——这条就是「报出的行号是塌缩后坐标」的现场证据。
        let listed: Vec<String> = got
            .warnings
            .iter()
            .map(|w| format!("{}:{}", w.target, w.lineno))
            .collect();
        assert_eq!(listed, ["dead2.md:2"]);
    }

    #[test]
    fn walk_order_differs_from_path_sort() {
        // os.walk 是前序深度优先：同一目录的文件**先于**子目录里的文件，
        // 所以 a/z.md 排在 a/b/c.md 之前——按整条路径排序会得到相反的次序。
        let dir = crate::TempDir::new("links-walk");
        dir.write("a/z.md", "# Z\n");
        dir.write("a/b/c.md", "# C\n");
        let got: Vec<String> = iter_markdown(&dir.path.to_string_lossy())
            .into_iter()
            .map(|(_, rel)| rel)
            .collect();
        assert_eq!(got, ["a/z.md", "a/b/c.md"]);
        let mut by_path = got.clone();
        by_path.sort();
        assert_eq!(by_path, ["a/b/c.md", "a/z.md"]);
    }

    #[test]
    fn symlinked_dirs_are_listed_but_not_walked() {
        let dir = crate::TempDir::new("links-symlink");
        dir.write("real/x.md", "[y](nowhere.md)\n");
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("real"), dir.join("linkdir")).expect("建软链应当成功");
        let listed: Vec<String> = iter_markdown(&dir.path.to_string_lossy())
            .into_iter()
            .map(|(_, rel)| rel)
            .collect();
        // 只走进去一次：软链目录不再产出条目（python 的 os.walk 同样如此）。
        assert_eq!(listed, ["real/x.md"]);
    }

    #[test]
    fn exclusion_tables_are_the_documented_set() {
        for rel in [
            "CHANGELOG.md",
            "target/a.md",
            "crates/web/dist/a.md",
            "vendor/a.md",
            "out-full/a.md",
            "web/reports/a.md",
            "web/evidence/a.md",
            ".workbuddy/a.md",
        ] {
            assert!(is_excluded_file(rel), "{rel} 应当被排除");
        }
        for rel in ["README.md", "docs/CHANGELOG-notes.md", "web/index.md"] {
            assert!(!is_excluded_file(rel), "{rel} 不该被排除");
        }
        // 目录侧补尾斜杠、文件侧不补：同名不同判是原样（见 EXCLUDE_REL_PREFIXES 的注释）。
        assert!(is_excluded_dir("web/reports"));
        assert!(!is_excluded_file("web/reports"));
        assert!(is_excluded_dir("docs/out-2026"));
        assert!(!is_excluded_dir("docs"));
        assert!(!is_excluded_dir(""));
    }

    #[test]
    fn existence_is_case_sensitive_even_where_the_fs_is_not() {
        let dir = crate::TempDir::new("links-case");
        dir.write("Upper/UPPER.md", "# 大写\n");
        let root = dir.path.to_string_lossy().into_owned();
        let exact = format!("{root}/Upper/UPPER.md");
        let wrong_dir = format!("{root}/upper/UPPER.md");
        assert!(exists_exact(&exact, &root));
        // 小写目录名在本机文件系统上「存在」，但逐段对照会抓住它——推到 Linux 就是 404。
        assert!(!exists_exact(&wrong_dir, &root));
        // 仓库外：只能按本机结果放过。（macOS 没有 /etc/hostname，这里用两份都有的一份。）
        assert!(exists_exact("/etc/hosts", &root));
    }

    #[test]
    fn dedupe_is_per_line() {
        let dir = crate::TempDir::new("links-dedupe");
        dir.write(
            "a.md",
            "[x](b.md) [x](b.md)\n\n[y](b.md)\n[x](b.md)\n[b]: c.md\n[x](b.md)\n",
        );
        let got = check(&dir.path.to_string_lossy()).expect("临时树应当可读");
        // 实测（原 python 跑同一棵树）：`共查 1 个文件，5 条链接`。第 1 行重复只记一次，
        // 而不同行的同名目标各记一次（去重键是 (行, 目标) 而不是目标）；引用定义那行算的是
        // c.md，不算 b.md。
        let seen: Vec<(usize, String)> = got
            .links
            .iter()
            .map(|l| (l.lineno, l.target.clone()))
            .collect();
        assert_eq!(
            seen,
            [
                (1, "b.md".to_string()),
                (3, "b.md".to_string()),
                (4, "b.md".to_string()),
                (5, "c.md".to_string()),
                (6, "b.md".to_string()),
            ]
        );
    }

    /// 覆盖表只加不减：逐码点验 crate 侧的答复，并钉住段数、码点数与几个基准真值。
    ///
    /// 将来 crate 的表升到 17.0 时，段里会从 `Cn` 变成 `L*` / `N*` / `M*`，下面的断言仍成立
    /// （表变冗余，可删可留）；若哪天某段被判成别的类别，那是真冲突，当场红。
    #[test]
    fn override_table_is_one_directional() {
        let count =
            |t: &[(u32, u32)]| -> usize { t.iter().map(|&(a, b)| (b - a + 1) as usize).sum() };
        assert_eq!(count(&ALNUM_HOLES), 4657, "ALNUM_HOLES 覆盖的码点数");
        assert_eq!(count(&MARK_HOLES), 42, "MARK_HOLES 覆盖的码点数");
        let crate_allows = |ab: &str, allowed: &str| {
            ab == "Cn" || ab.chars().next().is_some_and(|c| allowed.contains(c))
        };
        for (holes, allowed) in [
            (&ALNUM_HOLES as &[(u32, u32)], "LN"),
            (&MARK_HOLES as &[(u32, u32)], "M"),
        ] {
            let mut prev: Option<u32> = None;
            for &(lo, hi) in holes {
                assert!(lo <= hi, "{lo:#06x}..{hi:#06x} 区间写反了");
                assert!(
                    prev.is_none_or(|p| lo > p),
                    "{lo:#06x} 与上一段重叠，该合并"
                );
                prev = Some(hi);
                for cp in lo..=hi {
                    let Some(c) = char::from_u32(cp) else {
                        continue;
                    };
                    let ab = category_abbr(c);
                    assert!(
                        crate_allows(ab, allowed),
                        "{cp:#06x} 在覆盖表里，crate 却判 {ab}"
                    );
                }
            }
        }
        // 基准表（17.0）收录、crate（16.0）判 Cn 的一侧。
        assert!(py_isalnum('\u{10940}'), "SIDETIC LETTER N01");
        assert!(py_isalnum('\u{323B0}'), "CJK 扩展（17.0 新增 4,298 个）");
        assert!(is_mark('\u{1ad0}'), "17.0 新增组合标记");
        assert!(!is_mark('\u{10940}'), "补字母不该顺手补成标记");
        // 两侧都不分配的一侧：覆盖表不许顺手放行。
        assert!(!py_isalnum('\u{0378}'));
        assert!(!is_mark('\u{0378}'));
        // 常规字符不许被带偏。
        assert!(py_isalnum('\u{4e00}'));
        assert!(py_isalnum('\u{2460}'), "①（No）");
        assert!(!py_isalnum('\u{b7}'), "\u{00b7}（Po）");
        assert!(!py_isalnum('\u{0301}'));
        assert!(is_mark('\u{0301}'));
    }

    #[test]
    fn py_repr_matches_python_on_every_branch() {
        // 真值全部取自 python 3 实测（`repr(s)`），不是「看着像」。
        assert_eq!(py_repr("24322"), "'24322'");
        assert_eq!(py_repr(" "), "' '");
        assert_eq!(py_repr("  "), "'  '");
        // 引号选择：含单引号不含双引号 → 双引号包裹且不转义；两者都含 → 单引号 + 转义单引号。
        assert_eq!(py_repr("a'b"), "\"a'b\"");
        assert_eq!(py_repr("a\"b"), "'a\"b'");
        assert_eq!(py_repr("它's \"quoted\""), "'它\\'s \"quoted\"'");
        assert_eq!(py_repr("a\\b"), "'a\\\\b'");
        // 只有 \n \r \t 有短转义；\x0b / \x0c 仍走 \xNN（python 自己也没给它们短转义）。
        assert_eq!(py_repr("a\nb"), "'a\\nb'");
        assert_eq!(py_repr("\u{b}\u{c}\r\t"), "'\\x0b\\x0c\\r\\t'");
        // 不可打印按类别走 \x / \u / \U；可打印的非 ASCII（中文、emoji）原样输出。
        assert_eq!(py_repr("\u{0}\u{1f}\u{7f}"), "'\\x00\\x1f\\x7f'");
        assert_eq!(py_repr("\u{200b}\u{2028}"), "'\\u200b\\u2028'");
        assert_eq!(py_repr("😀合"), "'😀合'");
        // 真实树上出现过的那一条豁免前缀（带中文、两种引号、换行与制表符）。
        assert_eq!(
            py_repr("https://带中文.example/它's \"quoted\"\n制表\t"),
            "'https://带中文.example/它\\'s \"quoted\"\\n制表\\t'"
        );
        assert_eq!(py_repr_list(&[]), "[]");
        assert_eq!(
            py_repr_list(&["MB".to_string(), "ms".to_string()]),
            "['MB', 'ms']"
        );
        assert_eq!(
            py_repr_list(&["a".into(), "b\\c".into()]),
            "['a', 'b\\\\c']"
        );
    }

    #[test]
    fn the_cli_selftest_passes() {
        assert_eq!(selftest(), 0);
    }
}
