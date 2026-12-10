//! 只解析 `check-architecture` 需要的那一小片 TOML。
//!
//! 为什么不引 `toml` / `toml_edit`：`crates/gates` 的立场是「只依赖 workspace 已有的
//! `sha2`」（D129）——这个 crate 每次 `just web` 都要被 trunk 的钩子调起一次，多一条
//! 直接依赖就多一次编译与一处版本对齐。而这里要的只是「依赖表里有没有 `path` 与
//! `workspace = true`」，不是整份 TOML 的语义。
//!
//! 手写解析器的风险很明确：**解析漏一种写法，依赖方向检查就静默失效**——它不会报错，
//! 只会少几条边。所以这一层的判据不是「读一遍觉得覆盖够了」，而是两处：
//! `toml_min` 的单测钉住真实仓库里出现过的每种写法（含跨行内联表、带引号的表名、
//! 行尾注释、`[[bin]]`），以及 `arch.rs` 的 `--facts` 与迁移前 python 的
//! `[workspace.dependencies]` / 每 crate 依赖集合逐项对账（见 `docs/DECISIONS.md`）。
//!
//! 未支持而 python `tomllib` 支持的写法，命中即退 2（不静默给绿）：多行基本字符串
//! `"""`、`\uXXXX` 之外的转义语义我们只按原样保留、日期时间只当裸值。
//!
//! 点号键（`version.workspace = true`）是必须支持的：每个 `crates/*/Cargo.toml` 的
//! 第 3 行就是它。它的语义是「沿路径建嵌套表」，和表头 `[a.b]` 走同一条写入路径。

/// 一个 TOML 值。只建模判定用得上的形态，其余归 `Bare`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Toml {
    Str(String),
    Bool(bool),
    /// 数字、日期，以及判定不关心的一切标量。
    Bare(String),
    Array(Vec<Toml>),
    /// `[表]` 与 `{ 内联表 }` 共用：保持文件里的出现顺序，判定只看键名不看顺序。
    Table(Vec<(String, Toml)>),
}

impl Toml {
    pub(crate) fn get(&self, key: &str) -> Option<&Toml> {
        match self {
            Toml::Table(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Toml::Str(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn is_true(&self) -> bool {
        matches!(self, Toml::Bool(true))
    }
}

/// 解析失败 = 这份 TOML 有我们没实现的写法。调用方据此退 2，而不是当作「没有依赖」。
pub(crate) fn parse(text: &str) -> Result<Toml, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut p = Parser { s: &chars, i: 0 };
    let mut root: Vec<(String, Toml)> = Vec::new();
    // 当前表路径（点分）。None 表示顶层键值属于根表。
    let mut path: Vec<String> = Vec::new();

    loop {
        p.skip_blank();
        if p.eof() {
            break;
        }
        if p.peek() == '[' {
            path = p.table_header()?;
            p.skip_inline_blank();
            if !p.eof() && p.peek() != '\n' {
                return Err(format!("表头后有杂质：第 {} 行", p.line()));
            }
            continue;
        }
        let keys = p.key_path()?;
        p.skip_inline_blank();
        if p.peek() != '=' {
            return Err(format!(
                "键 {} 后面没有等号：第 {} 行",
                keys.join("."),
                p.line()
            ));
        }
        p.bump();
        p.skip_inline_blank();
        let value = p.value()?;
        // 表头路径 + 点号键路径 = 完整落点，与 python tomllib 的嵌套语义一致。
        let mut full = path.clone();
        full.extend(keys);
        insert_path(&mut root, &full, value);
        p.skip_inline_blank();
        if !p.eof() && p.peek() != '\n' {
            return Err(format!("值后面还有内容：第 {} 行", p.line()));
        }
    }
    Ok(Toml::Table(root))
}

/// 沿 `path` 走到倒数第二段，把最后一段当键写入 `value`；中间缺的表按需创建。
///
/// 表头 `[a.b]` 的段与点号键 `c.d` 的段汇到同一条路径上，所以「`[a.b]` 里写 `c = 1`」
/// 与「顶层写 `a.b.c = 1`」得到同一棵树——python 的 `tomllib` 就是这个语义。
fn insert_path(root: &mut Vec<(String, Toml)>, path: &[String], value: Toml) {
    let (leaf, parents) = match path.split_last() {
        Some(pair) => pair,
        None => return, // 空路径只可能来自没读完的键，调用方读键时已报错
    };
    let mut node = root;
    for seg in parents {
        if !node.iter().any(|(k, _)| k == seg) {
            node.push((seg.clone(), Toml::Table(Vec::new())));
        }
        let entry = node
            .iter_mut()
            .find(|(k, _)| k == seg)
            .expect("刚保证过存在");
        match &mut entry.1 {
            Toml::Table(entries) => node = entries,
            // 同一路径既当表又当标量，TOML 本身不合法：后面的写入直接丢弃，
            // 由调用方在读不到期望结构时报「清单格式变了」。
            _ => return,
        }
    }
    if let Some(existing) = node.iter_mut().find(|(k, _)| k == leaf) {
        // 后写覆盖先写，和 python 的 dict 赋值一致。
        existing.1 = value;
        return;
    }
    node.push((leaf.clone(), value));
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
}

impl<'a> Parser<'a> {
    fn eof(&self) -> bool {
        self.i >= self.s.len()
    }

    fn peek(&self) -> char {
        self.s.get(self.i).copied().unwrap_or('\0')
    }

    fn at(&self, off: usize) -> char {
        self.s.get(self.i + off).copied().unwrap_or('\0')
    }

    fn bump(&mut self) {
        self.i += 1;
    }

    fn line(&self) -> usize {
        self.s[..self.i.min(self.s.len())]
            .iter()
            .filter(|c| **c == '\n')
            .count()
            + 1
    }

    /// 跳过空白、换行与注释（表与键之间用）。
    fn skip_blank(&mut self) {
        loop {
            match self.peek() {
                ' ' | '\t' | '\r' | '\n' => self.bump(),
                '#' => {
                    while !self.eof() && self.peek() != '\n' {
                        self.bump();
                    }
                }
                _ => return,
            }
        }
    }

    /// 只跳水平空白与注释；换行留给调用方判「这一行是否已结束」。
    fn skip_inline_blank(&mut self) {
        loop {
            match self.peek() {
                ' ' | '\t' | '\r' => self.bump(),
                '#' => {
                    while !self.eof() && self.peek() != '\n' {
                        self.bump();
                    }
                }
                _ => return,
            }
        }
    }

    fn table_header(&mut self) -> Result<Vec<String>, String> {
        // `[[x]]`（数组套表）与 `[x]` 都按表处理：判定只读依赖表，二者差别不影响结论。
        let array_of = self.at(1) == '[';
        self.bump();
        if array_of {
            self.bump();
        }
        let mut segs: Vec<String> = Vec::new();
        loop {
            self.skip_inline_blank();
            segs.push(self.key()?);
            self.skip_inline_blank();
            match self.peek() {
                '.' => self.bump(),
                ']' => {
                    self.bump();
                    if array_of {
                        self.bump();
                    }
                    return Ok(segs);
                }
                _ => return Err(format!("表头没闭合：第 {} 行", self.line())),
            }
        }
    }

    /// 裸键、`"基本"`、`'字面'` 三种写法都要认——`[target.'cfg(unix)'.dependencies]`
    /// 用的就是第三种。
    fn key(&mut self) -> Result<String, String> {
        let c = self.peek();
        if c == '"' || c == '\'' {
            return self.string();
        }
        let start = self.i;
        while matches!(self.peek(), 'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_') {
            self.bump();
        }
        if start == self.i {
            return Err(format!("空键名：第 {} 行", self.line()));
        }
        Ok(self.s[start..self.i].iter().collect())
    }

    /// 点号键读成路径：`version.workspace` → `["version", "workspace"]`。
    ///
    /// 试读下一段前先记住位置：等号不是点号时要退回，否则调用方看到的
    /// `peek()` 已经被空白跳掉，错误行号也会飘。
    fn key_path(&mut self) -> Result<Vec<String>, String> {
        let mut segs = vec![self.key()?];
        loop {
            let save = self.i;
            self.skip_inline_blank();
            if self.peek() != '.' {
                self.i = save;
                return Ok(segs);
            }
            self.bump();
            self.skip_inline_blank();
            segs.push(self.key()?);
        }
    }

    fn string(&mut self) -> Result<String, String> {
        let quote = self.peek();
        if self.at(1) == quote && self.at(2) == quote {
            return Err(format!(
                "还没实现多行字符串（第 {} 行）——真实 Cargo.toml 里没有这种写法",
                self.line()
            ));
        }
        self.bump();
        let mut out = String::new();
        loop {
            if self.eof() {
                return Err(format!("字符串没闭合：第 {} 行", self.line()));
            }
            let c = self.peek();
            self.bump();
            if c == quote {
                return Ok(out);
            }
            if c == '\n' {
                return Err(format!("字符串跨行没闭合：第 {} 行", self.line()));
            }
            if c == '\\' && quote == '"' {
                let esc = self.peek();
                self.bump();
                out.push(match esc {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    '"' => '"',
                    '\\' => '\\',
                    other => other,
                });
                continue;
            }
            out.push(c);
        }
    }

    fn value(&mut self) -> Result<Toml, String> {
        match self.peek() {
            '"' | '\'' => Ok(Toml::Str(self.string()?)),
            '{' => {
                self.bump();
                let mut entries: Vec<(String, Toml)> = Vec::new();
                loop {
                    self.skip_blank();
                    if self.eof() {
                        return Err(format!("内联表没闭合：第 {} 行", self.line()));
                    }
                    if self.peek() == '}' {
                        self.bump();
                        return Ok(Toml::Table(entries));
                    }
                    let keys = self.key_path()?;
                    self.skip_inline_blank();
                    if self.peek() != '=' {
                        return Err(format!("内联表键 {} 后没有等号", keys.join(".")));
                    }
                    self.bump();
                    self.skip_inline_blank();
                    let val = self.value()?;
                    insert_path(&mut entries, &keys, val);
                    self.skip_blank();
                    match self.peek() {
                        ',' => {
                            self.bump();
                        }
                        '}' => {
                            self.bump();
                            return Ok(Toml::Table(entries));
                        }
                        _ => return Err(format!("内联表分隔符缺失：第 {} 行", self.line())),
                    }
                }
            }
            '[' => {
                self.bump();
                let mut items: Vec<Toml> = Vec::new();
                loop {
                    self.skip_blank();
                    if self.eof() {
                        return Err(format!("数组没闭合：第 {} 行", self.line()));
                    }
                    if self.peek() == ']' {
                        self.bump();
                        return Ok(Toml::Array(items));
                    }
                    items.push(self.value()?);
                    self.skip_blank();
                    match self.peek() {
                        ',' => self.bump(),
                        ']' => {
                            self.bump();
                            return Ok(Toml::Array(items));
                        }
                        _ => return Err(format!("数组分隔符缺失：第 {} 行", self.line())),
                    }
                }
            }
            _ => {
                let start = self.i;
                while !self.eof() && !matches!(self.peek(), '\n' | '\r' | ',' | ']' | '}' | '#') {
                    self.bump();
                }
                let raw: String = self.s[start..self.i].iter().collect();
                let token = raw.trim().to_string();
                Ok(match token.as_str() {
                    "true" => Toml::Bool(true),
                    "false" => Toml::Bool(false),
                    _ => Toml::Bare(token),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(text: &str) -> Toml {
        parse(text).unwrap_or_else(|err| panic!("解析失败：{err}"))
    }

    /// 真实仓库里 `crates/api/Cargo.toml` 的形状：内联表 + 跨行数组 + 行尾注释。
    #[test]
    fn parses_multiline_inline_table_and_comments() {
        let doc = t("# 注释\n\
             [package]\n\
             name = \"assay-api\" # 行尾注释\n\
             [dependencies]\n\
             assay-core = { path = \"../core\" }   # 内部依赖\n\
             tokio = { version = \"1\", features = [\n\
               \"macros\",\n\
               \"rt\",\n\
             ] }\n\
             clap = { workspace = true }\n");
        assert_eq!(
            doc.get("package")
                .and_then(|p| p.get("name"))
                .and_then(Toml::as_str),
            Some("assay-api")
        );
        let deps = doc.get("dependencies").expect("依赖表");
        assert_eq!(
            deps.get("assay-core")
                .and_then(|d| d.get("path"))
                .and_then(Toml::as_str),
            Some("../core")
        );
        assert!(deps
            .get("clap")
            .is_some_and(|d| d.get("workspace").is_some_and(Toml::is_true)));
        // 跨行数组没把下一键吞掉，也没把上一键的边界算错。
        assert_eq!(deps.get("tokio").and_then(|d| d.get("path")), None);
    }

    /// `[target.'cfg(unix)'.dependencies]`：带引号的表名段要还原成普通段。
    #[test]
    fn parses_quoted_table_segment() {
        let doc = t("[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n");
        assert_eq!(
            doc.get("target")
                .and_then(|x| x.get("cfg(unix)"))
                .and_then(|x| x.get("dependencies"))
                .and_then(|x| x.get("libc"))
                .and_then(Toml::as_str),
            Some("0.2")
        );
    }

    /// 数组套表（`[[bin]]`）与重复键：后者覆盖前者，和 python 的 dict 一致。
    #[test]
    fn array_of_tables_and_overwrite() {
        let doc = t(
            "[[bin]]\nname = \"a\"\npath = \"src/main.rs\"\n\n[p]\nname = \"x\"\nname = \"y\"\n",
        );
        assert_eq!(doc.get("bin").map(|_| true), Some(true));
        assert_eq!(
            doc.get("p")
                .and_then(|p| p.get("name"))
                .and_then(Toml::as_str),
            Some("y")
        );
    }

    /// 点号键：真实 `crates/*/Cargo.toml` 第 3 行的 `version.workspace = true` 就是它。
    /// 不支持这一种写法，`check-architecture` 在真实仓库上连清单都读不进来。
    #[test]
    fn parses_dotted_keys() {
        let doc = t("[package]\n\
             version.workspace = true\n\
             [dependencies]\n\
             assay-core = { workspace = true }\n\
             serde.version = \"1\"\n");
        // 点号键落成嵌套表：`version.workspace = true` 读作 `package.version.workspace`，
        // 而不是「version 这个键等于 true」——tomllib 就是这个语义。
        assert!(doc
            .get("package")
            .and_then(|p| p.get("version"))
            .is_some_and(|v| v.get("workspace").is_some_and(Toml::is_true)));
        assert!(doc
            .get("dependencies")
            .and_then(|d| d.get("assay-core"))
            .is_some_and(|d| d.get("workspace").is_some_and(Toml::is_true)));
        // 内联表里的点号键同样落成嵌套表（TOML 1.0 的 ABNF 允许）。
        assert_eq!(
            doc.get("dependencies")
                .and_then(|d| d.get("serde"))
                .and_then(|s| s.get("version"))
                .and_then(Toml::as_str),
            Some("1")
        );
        // 表头路径与点号键路径拼接，而不是各写各的。
        let doc = t("[a.b]\nc.d = \"x\"\n");
        assert_eq!(
            doc.get("a")
                .and_then(|a| a.get("b"))
                .and_then(|b| b.get("c"))
                .and_then(|c| c.get("d"))
                .and_then(Toml::as_str),
            Some("x")
        );
        // 中间层只能存在一份：`[a]` 已把 a 建成表后，`[a.b]` 要往上叠而不是覆盖。
        let doc = t("[a]\nn = \"1\"\n\n[a.b]\nm = \"2\"\n");
        assert_eq!(
            doc.get("a").and_then(|a| a.get("n")).and_then(Toml::as_str),
            Some("1")
        );
        assert_eq!(
            doc.get("a")
                .and_then(|a| a.get("b"))
                .and_then(|b| b.get("m"))
                .and_then(Toml::as_str),
            Some("2")
        );
    }

    /// 没实现的写法必须报错，不能悄悄给一个「读不到依赖」的结果。
    #[test]
    fn rejects_unsupported_and_malformed() {
        assert!(parse("[a]\nk = \"\"\"\ntext\n\"\"\"\n").is_err());
        assert!(parse("[a\nk = 1\n").is_err());
        assert!(parse("[a]\nk 1\n").is_err());
    }
}
