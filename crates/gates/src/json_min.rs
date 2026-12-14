//! 只解析数字核对门禁需要的那一小片 JSON —— `json.loads` 的**子集**，零依赖。
//!
//! 为什么不引 `serde_json`（这条口径同时管着 `check-audit-sources` 那一批，见 D139）：
//! `crates/gates` 每次 `just web` 都被 trunk 的 `post_build` 钩子调起一次，D131 算过的账
//! 在这里一模一样——多付的不是「依赖树大小」（`serde_json` 早在 `Cargo.lock` 里，
//! core / judge / cli / web / api 五个 crate 都在用），而是 `cargo build -p assay-gates`
//! 这一条编译单元：实测 gates 当前 `cargo tree` 13 个 crate，直接引 `serde_json` 要再进
//! itoa / memchr / ryu / serde / serde_core 五条。而本门禁对 JSON 的用法只有
//! 「取字段、取长度、按下标、按等值过滤计数」，加上「把读到的那份原样写回去」——
//! `Value` 的任意精度一条都不用。
//!
//! **收窄的方向必须是「更红」**，这是本模块唯一的正确性要求（同 D133 的立场）：
//! 凡是 python 接受而我们没实现的写法，一律 `Err` → 调用方记一条「引用解析失败」→ 退 1。
//! 下面每一条都在注释里写明 python 侧会给出什么，以及我们为什么不会因此给出**绿**：
//!
//! | 写法 | python `json.loads` | 本实现 | 后果 |
//! |---|---|---|---|
//! | `NaN` / `Infinity` / `-Infinity` | 默认**接受**（非标准扩展） | `Err` | 红。且即便接受，`f"{nan:g}"` = `nan` 也和正文对不上，两侧都红 |
//! | 大整数（> i64） | 任意精度，千分位照打 | `Err` | 红。宁可报「引用坏了」也不打一个饱和错的数 |
//! | 整数字面量带 Nd 数字（`1２`） | `NUMBER_RE` 的 `\d` 认 Unicode Nd，`int("1２")==12` | `Err` | 红，同 D133 的 `\d` 口径 |
//! | 落单代理 `\uD800` | 接受（串里留一个孤立代理码点） | `Err` | 红。`String` 装不下孤立代理 |
//! | 数组尾逗号 `[1,]`、`//` 注释、单引号串 | 全部**拒绝** | `Err` | 与 python 同向 |
//! | 对象重复键 | 后者胜 | `get` 取**最后**一个 | 与 python 同向（不是更红，是逐字相同） |
//! | 顶层是标量（`123`） | 接受 | 接受 | 同向 |
//!
//! `Float` 只在**正文真的会打到它**的时候才有意义：`expected_text` 里
//! `float(v).is_integer()` 为假才走 `f"{v:g}"`。真实树上三份被引用的产物
//! （`web/data.json`、`docs/ARTIFACT_FACTS.json`、`web/TopProofs.lean`）取到的值**全是整数**
//! （实测：六条 `summary.*` 与九条 ARTIFACT 字段都是 `int`），所以 `%g` 这条路在真实树上
//! 是死的——它由 `claims.rs` 的自测与对账的合成样本钉住，不靠「真实树绿」证明。

use std::fmt::Write as _;

/// 一个 JSON 值。`Int` / `Float` 分开存，因为 python 侧 `int` 与 `float` 的**打印规则不同**
/// （前者直接千分位，后者先问 `is_integer()` 再决定走 `%g`），合并成一个 f64 就分不出来了。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Array(Vec<Json>),
    /// 保序的键值对。重复键**不去重**，由 [`Json::get`] 取最后一个，对齐 python 的后者胜。
    Object(Vec<(String, Json)>),
}

impl Json {
    /// 字段查找：命中多个时取**最后一个**（python `dict` 的重复键是后写覆盖前写）。
    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(entries) => entries.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// 顶层是不是对象（`read_json_ref` 的 `#theorems` 双语义要靠它分流）。
    pub(crate) fn is_dict(&self) -> bool {
        matches!(self, Json::Object(_))
    }

    /// 只给单测用：`claims.rs` 里需要数组语义的两处都直接 `match`，因为那里还要区分
    /// 「不是数组」与「是空数组」并各自给出不同的话。
    #[cfg(test)]
    pub(crate) fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    /// `type(v).__name__`，给 `--facts` 用：两侧对账时「值是 500 还是 500.0」必须能看见，
    /// 光看打印结果分不出 `int` 与 `float`（`500.0` 打印出来也是 `500`）。
    pub(crate) fn type_name(&self) -> &'static str {
        match self {
            Json::Null => "NoneType",
            Json::Bool(_) => "bool",
            Json::Int(_) => "int",
            Json::Float(_) => "float",
            Json::Str(_) => "str",
            Json::Array(_) => "list",
            Json::Object(_) => "dict",
        }
    }

    /// 取整数值，语义是 python 的 `int(v)`：`float` 向零截断，`bool` 给 0 / 1，
    /// 数字串按 `int(str)` 收（含前后空白与 `+`）。超范围或收不了 → `Err`（更红）。
    ///
    /// 只有一条调用方：`#theorems` 在顶层是数组时算 `sum(int(x["cols"]) for x in cur)`。
    pub(crate) fn to_py_int(&self) -> Result<i64, String> {
        match self {
            Json::Int(n) => Ok(*n),
            Json::Bool(b) => Ok(i64::from(*b)),
            Json::Float(f) => {
                if !f.is_finite() || f.abs() >= 9_223_372_036_854_775_808.0 {
                    return Err(format!("值超出整数范围：{f:?}"));
                }
                Ok(f.trunc() as i64)
            }
            Json::Str(s) => {
                let t = py_strip_int_arg(s);
                let (sign, body) = match t.as_bytes().first() {
                    Some(b'-') => (-1i64, &t[1..]),
                    Some(b'+') => (1i64, &t[1..]),
                    _ => (1i64, t),
                };
                // python 的 `int()` 认下划线分隔（`int("1_2")==12`）；这里不认 → Err → 红。
                if body.is_empty() || !body.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(format!("不是整数串：{s:?}"));
                }
                body.parse::<i64>()
                    .map(|n| sign * n)
                    .map_err(|_| format!("整数溢出：{s:?}"))
            }
            other => Err(format!("不是数字（拿到 {}）", other.type_name())),
        }
    }

    /// `str(v)` 的标量部分，给 `where:` 的等值过滤用。
    ///
    /// 复合值（list / dict）刻意 `Err`：python 会给出 `"[1, 2]"` 这种带空格的 repr，
    /// 文档里没有任何一条引用指向复合值（实测 21 条机核引用的取值全是 `int`），
    /// 复刻它只会多一处没人核的字符串拼接。走 `Err` 的方向是**红**。
    pub(crate) fn py_str(&self) -> Result<String, String> {
        Ok(match self {
            Json::Null => "None".to_string(),
            Json::Bool(true) => "True".to_string(),
            Json::Bool(false) => "False".to_string(),
            Json::Int(n) => n.to_string(),
            Json::Float(f) => py_float_repr(*f),
            Json::Str(s) => s.clone(),
            other => {
                return Err(format!(
                    "where: 的值是 {}，不参与等值比较",
                    other.type_name()
                ))
            }
        })
    }
}

/// python `int(s)` 去掉的那圈空白：`str.strip()` 的口径，交给 `pyscan::py_strip` 的调用方做，
/// 这里只补 `int()` 特有的那一层（`\x1c-\x1f` 对 `int()` 不是空白，对 `str.strip()` 是）。
fn py_strip_int_arg(s: &str) -> &str {
    let start = s
        .char_indices()
        .find(|(_, c)| !matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}'))
        .map_or(s.len(), |(i, _)| i);
    let end = s
        .char_indices()
        .rev()
        .find(|(_, c)| !matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}'))
        .map_or(0, |(i, c)| i + c.len_utf8());
    if start >= end {
        ""
    } else {
        &s[start..end]
    }
}

/// `repr(float)`：最短往返表示，且**整数值也带 `.0`**（`repr(2.0)` = `'2.0'`，
/// 而 `str(2)` = `'2'`——`where:` 比的是这个串，差一格就换答案）。
///
/// Rust 的 `{:?}` 与 python 的 `repr` 在科学计数法阈值上不同（`1e16` python 打
/// `'1e+16'`，Rust 打 `10000000000000000.0`），所以这里只用于**标量等值比较**，
/// 而真实树上没有任何一条 `where:` 指向浮点值（实测）。这条差异登记在案。
fn py_float_repr(v: f64) -> String {
    if v == 0.0 {
        return if v.is_sign_negative() {
            "-0.0".to_string()
        } else {
            "0.0".to_string()
        };
    }
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e16 {
        let mut s = format!("{v}");
        if !s.contains('.') && !s.contains('e') {
            s.push_str(".0");
        }
        return s;
    }
    format!("{v}")
}

/// 解析入口。失败 = 这份 JSON 有 `json.loads` 接受而我们没写的写法，调用方据此记
/// 「引用解析失败」（退 1），**绝不**当成「字段不存在」或「没有这条引用」。
pub(crate) fn parse(text: &str) -> Result<Json, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut p = Reader { s: &chars, i: 0 };
    p.skip_json_ws();
    let v = p.value()?;
    p.skip_json_ws();
    if p.i != p.s.len() {
        return Err(format!("顶层值后面还有内容：第 {} 行", p.line()));
    }
    Ok(v)
}

struct Reader<'a> {
    s: &'a [char],
    i: usize,
}

impl Reader<'_> {
    fn line(&self) -> usize {
        self.s[..self.i.min(self.s.len())]
            .iter()
            .filter(|c| **c == '\n')
            .count()
            + 1
    }

    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    /// `json.decoder.WHITESPACE`：只有这四种，`str.isspace()` 认的一大批 Unicode 空白**不算**。
    ///
    /// 刻意不叫 `skip_ws`，也不复用 [`crate::strip::skip_ws`]：那一份吃的是 Rust 的
    /// `char::is_whitespace()`（Unicode 全宽），语义是「扫源码时什么算空白」；这一份的语义是
    /// 「JSON 语法允许哪四个字符」。两者差一整批码点，同名会让后来人以为可以互换，而换错的
    /// 表现是「U+00A0 开头的产物解析失败」或「本该失败的产物解析成功」。
    /// 不变量 17 的 `unique` 钉着 strip 那份的签名（带左括号那条字面量），正是它把这次撞名
    /// 当场拦下来的——连注释里复述一遍都会被算进计数，这条注释本身就是那类误报的样子。
    fn skip_json_ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.i += 1;
        }
    }

    fn value(&mut self) -> Result<Json, String> {
        match self.peek() {
            Some('{') => self.object(),
            Some('[') => self.array(),
            Some('"') => Ok(Json::Str(self.string()?)),
            Some('t') => self.lit("true", Json::Bool(true)),
            Some('f') => self.lit("false", Json::Bool(false)),
            Some('n') => self.lit("null", Json::Null),
            Some(c) if c == '-' || c.is_ascii_digit() => self.number(),
            _ => Err(format!(
                "第 {} 行不是合法的 JSON 值（读到 {:?}）",
                self.line(),
                self.peek()
                    .map_or_else(|| "结尾".to_string(), |c| c.to_string())
            )),
        }
    }

    fn lit(&mut self, word: &str, out: Json) -> Result<Json, String> {
        let chars = word.chars().collect::<Vec<char>>();
        if self.s.len() - self.i >= chars.len() && self.s[self.i..self.i + chars.len()] == chars[..]
        {
            self.i += chars.len();
            Ok(out)
        } else {
            Err(format!("第 {} 处期望 `{word}`", self.line()))
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        self.i += 1; // '{'
        let mut out = Vec::new();
        self.skip_json_ws();
        if self.peek() == Some('}') {
            self.i += 1;
            return Ok(Json::Object(out));
        }
        loop {
            self.skip_json_ws();
            if self.peek() != Some('"') {
                return Err(format!("第 {} 行的键不是字符串", self.line()));
            }
            let key = self.string()?;
            self.skip_json_ws();
            if self.peek() != Some(':') {
                return Err(format!("键 {key} 后面没有冒号：第 {} 行", self.line()));
            }
            self.i += 1;
            self.skip_json_ws();
            let val = self.value()?;
            out.push((key, val));
            self.skip_json_ws();
            match self.peek() {
                Some(',') => self.i += 1,
                Some('}') => {
                    self.i += 1;
                    return Ok(Json::Object(out));
                }
                _ => return Err(format!("对象没闭合：第 {} 行", self.line())),
            }
        }
    }

    fn array(&mut self) -> Result<Json, String> {
        self.i += 1; // '['
        let mut out = Vec::new();
        self.skip_json_ws();
        if self.peek() == Some(']') {
            self.i += 1;
            return Ok(Json::Array(out));
        }
        loop {
            self.skip_json_ws();
            out.push(self.value()?);
            self.skip_json_ws();
            match self.peek() {
                Some(',') => self.i += 1,
                Some(']') => {
                    self.i += 1;
                    return Ok(Json::Array(out));
                }
                _ => return Err(format!("数组没闭合：第 {} 行", self.line())),
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.i += 1; // 开引号
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return Err(format!("字符串没闭合：第 {} 行", self.line()));
            };
            self.i += 1;
            match c {
                '"' => return Ok(out),
                '\\' => out.push(self.escape()?),
                c if (c as u32) < 0x20 => {
                    // `strict=True`（python 默认）：裸控制字符是错，不是「照收」。
                    return Err(format!("第 {} 行字符串里有裸控制字符", self.line()));
                }
                c => out.push(c),
            }
        }
    }

    fn escape(&mut self) -> Result<char, String> {
        let Some(e) = self.peek() else {
            return Err(format!("转义被截断：第 {} 行", self.line()));
        };
        self.i += 1;
        Ok(match e {
            '"' | '\\' | '/' => e,
            'b' => '\u{8}',
            'f' => '\u{c}',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'u' => self.unicode_escape()?,
            other => return Err(format!("不认的转义 `\\{other}`：第 {} 行", self.line())),
        })
    }

    /// `\uXXXX`，含高低代理对。落单的代理 → `Err`（python 会留一个孤立码点，`String` 装不下）。
    fn unicode_escape(&mut self) -> Result<char, String> {
        let hi = self.hex4()?;
        if (0xDC00..0xE000).contains(&hi) {
            return Err("遇到没有前导代理的低代理".to_string());
        }
        if !(0xD800..0xDC00).contains(&hi) {
            return char::from_u32(hi).ok_or_else(|| "码点不是合法的 Unicode".to_string());
        }
        if self.peek() == Some('\\') && self.s.get(self.i + 1) == Some(&'u') {
            self.i += 2;
            let lo = self.hex4()?;
            if (0xDC00..0xE000).contains(&lo) {
                let cp = 0x1_0000 + ((hi - 0xD800) << 10) + (lo - 0xDC00);
                return char::from_u32(cp).ok_or_else(|| "代理对组合出非法码点".to_string());
            }
            return Err("前导代理后面不是低代理".to_string());
        }
        Err("落单的高代理".to_string())
    }

    fn hex4(&mut self) -> Result<u32, String> {
        if self.i + 4 > self.s.len() {
            return Err("\\u 后面不足四位".to_string());
        }
        let mut n = 0u32;
        for k in 0..4 {
            let d = self.s[self.i + k]
                .to_digit(16)
                .ok_or_else(|| "\\u 后面不是十六进制".to_string())?;
            n = n * 16 + d;
        }
        self.i += 4;
        Ok(n)
    }

    /// `-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?`，无小数无指数才存 `Int`。
    ///
    /// 前导零（`01`）与 `.5`（缺整数部分）python 都拒，这里也拒；`+1` python 拒（首字符
    /// 必须在 `-0123456789` 里且正号不在文法内），这里同样拒。
    fn number(&mut self) -> Result<Json, String> {
        let start = self.i;
        if self.peek() == Some('-') {
            self.i += 1;
        }
        let int_digits = self.digits()?;
        if int_digits.len() > 1 && int_digits.starts_with('0') {
            return Err(format!("整数部分有前导零：第 {} 行", self.line()));
        }
        let mut is_float = false;
        if self.peek() == Some('.') {
            is_float = true;
            self.i += 1;
            let frac = self.digits()?;
            if frac.len() > 170 {
                return Err("小数位过长".to_string());
            }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            is_float = true;
            self.i += 1;
            if matches!(self.peek(), Some('+' | '-')) {
                self.i += 1;
            }
            self.digits()?;
        }
        let raw: String = self.s[start..self.i].iter().collect();
        // 只在 ASCII 数字之内才认定这个字面量：`1２` 这种混写 python 的 `\d` 会吃掉，
        // 这里 `digits()` 已在 `２` 处报错，方向是红（模块头的表）。
        if is_float {
            raw.parse::<f64>()
                .map(Json::Float)
                .map_err(|e| format!("浮点读不了（{e}）：{raw}"))
        } else {
            raw.parse::<i64>()
                .map(Json::Int)
                .map_err(|_| format!("整数超出 i64（python 用任意精度）：{raw}"))
        }
    }

    fn digits(&mut self) -> Result<String, String> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        if self.i == start {
            return Err(format!("第 {} 处缺数字", self.line()));
        }
        Ok(self.s[start..self.i].iter().collect())
    }
}

/// 千分位：`f"{n:,}"`。负号只管一次，分组从右往左。
pub(crate) fn group_thousands(n: i64) -> String {
    let neg = n < 0;
    let mut digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    while digits.len() > 3 {
        let split = digits.len() - 3;
        let tail = digits.split_off(split);
        // 先拼尾段再插逗号：反了会得到 `24322,`。`thousands_grouping_matches_format_spec` 钉这条。
        out.insert_str(0, &tail);
        out.insert(0, ',');
    }
    out.insert_str(0, &digits);
    if neg {
        out.insert(0, '-');
    }
    out
}

/// 定点小数，**ties-to-even**（与 python 的 `f"{x:.{k}f}"` 同一条舍入方向）。
///
/// 为什么手写：`format!("{:.1}", x)` 的舍入方向没有任何文档承诺过，而
/// `f"{a / b * 100:.1f}%"` 是判据本体——`(1, 8)` 这种正好落在 `.x5` 上的比值是**可达**的
/// 平局（1/8×100 = 12.5 不平，但 51/400×100 = 12.75 平）。平局时 python 取偶数，
/// 若 Rust 取上行，正文写 `12.8%` 在两侧会一个过一个不过。
///
/// 实现走 f64 的精确二进制分解：`v = m · 2^e`，把 `v · 10^k` 写成整数 / 2^shift 再比大小，
/// 全程 i128，没有第二次舍入。`k ≤ 6` 时 `5^k · m` 远在 i128 之内。
/// `k > 30` 时 `5^k` 自己就会溢出，而那种精度这里也用不到：先拦掉，走标准库那条退路。
pub(crate) fn fixed_half_even(v: f64, k: usize) -> String {
    if k > 30 {
        return format!("{v:.k$}");
    }
    if !v.is_finite() {
        return if v.is_nan() {
            "nan".to_string()
        } else if v > 0.0 {
            "inf".to_string()
        } else {
            "-inf".to_string()
        };
    }
    let (mant, exp, sign) = decompose(v);
    // v · 10^k = mant · 5^k · 2^(exp+k)。指数够大时它是精确整数（den = 1，无舍入），
    // 否则写成 `num / 2^shift` 再比大小，全程整数，没有第二次舍入。
    let twos = exp + k as i32;
    let base = (mant as i128).checked_mul(pow5(k));
    let (num, den) = match (base, twos) {
        (Some(n), t) if (0..110).contains(&t) => match n.checked_shl(t as u32) {
            Some(x) => (x, 1i128),
            None => return format!("{v:.k$}"),
        },
        (Some(n), t) if (-110..0).contains(&t) => (n, 1i128 << -t),
        // 超出 i128 的两端都只可能是「极大」或「极小到舍成 0」，而这两头都不在
        // 本门禁的可达域里（比值 `a / b * 100` 的 a、b 都是目录条数量级）。
        // 退回标准库格式化：它可能与 python 的舍入方向不同，但不同的方向只会是**红**。
        _ => return format!("{v:.k$}"),
    };
    let q = num / den;
    let r = num - q * den;
    let mut n = q.abs();
    let twice = r.abs() * 2;
    if twice > den || (twice == den && n % 2 == 1) {
        n += 1;
    }
    let s = n.to_string();
    let mut out = String::new();
    if sign {
        out.push('-');
    }
    if k == 0 {
        let _ = write!(out, "{s}");
    } else if s.len() > k {
        let cut = s.len() - k;
        let _ = write!(out, "{}.{}", &s[..cut], &s[cut..]);
    } else {
        // 位数不够时左边补零；`-0.0001` 配 `k=1` 走这条，符号在上面已经写进去了，
        // 于是得到 `-0.0`——python 的 `:.1f` 对负数舍到零时也保留负号，这里是同一条。
        let pad = k - s.len();
        let _ = write!(out, "0.{}{s}", "0".repeat(pad));
    }
    out
}

/// `%g`（precision = 6，python `f"{v:g}"` 的默认）：先按 6 位有效数字舍入，
/// 再按 C 的规则决定走科学计数还是定点，最后去掉尾随零。
///
/// 有效数字的舍入直接借 `format!("{:.5e}")`——实测它与 CPython 的 `{:.5e}` 在本仓遇到的
/// 全部取值以及一批刻意平局样本（`100000.5` → `1.00000e5`、`100001.5` → `1.00002e5`、
/// `1.234565` → `1.23456`）上逐字相同，两侧都是 ties-to-even（见 `.workbuddy/claims-fmt.py`）。
pub(crate) fn percent_g(v: f64) -> String {
    if v == 0.0 {
        return if v.is_sign_negative() { "-0" } else { "0" }.to_string();
    }
    if !v.is_finite() {
        return if v.is_nan() {
            "nan".to_string()
        } else if v > 0.0 {
            "inf".to_string()
        } else {
            "-inf".to_string()
        };
    }
    let sci = format!("{v:.5e}");
    // 形如 "-1.23457e-5"：拆出符号、有效数字串、十进制指数 X。
    let (sign, rest) = match sci.strip_prefix('-') {
        Some(r) => (true, r.to_string()),
        None => (false, sci.clone()),
    };
    let (mant, exp_raw) = rest.split_once('e').unwrap_or((rest.as_str(), "0"));
    let x: i32 = exp_raw.parse().unwrap_or(0);
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let trimmed = digits.trim_end_matches('0').to_string();
    let trimmed = if trimmed.is_empty() { "0" } else { &trimmed };
    let trimmed = trimmed.to_string();
    let prec: i32 = 6;
    let mut out = String::new();
    if sign {
        out.push('-');
    }
    if x < -4 || x >= prec {
        // 科学计数：d.dddddde±XX，指数至少两位、必带符号。
        let head = &trimmed[..1];
        let tail = &trimmed[1..];
        let _ = write!(out, "{head}");
        if !tail.is_empty() {
            let _ = write!(out, ".{tail}");
        }
        let _ = write!(out, "e{}{:02}", if x < 0 { '-' } else { '+' }, x.abs());
    } else if x >= 0 {
        let need = (x + 1) as usize;
        if trimmed.len() > need {
            let _ = write!(out, "{}.{}", &trimmed[..need], &trimmed[need..]);
        } else {
            let _ = write!(out, "{}{}", trimmed, "0".repeat(need - trimmed.len()));
        }
    } else {
        let _ = write!(out, "0.{}{}", "0".repeat((-x - 1) as usize), trimmed);
    }
    out
}

/// f64 → `(尾数, 指数, 负号)`，满足 `v = ±mant · 2^exp`，`mant` 为奇数（0 除外）。
fn decompose(v: f64) -> (u64, i32, bool) {
    let bits = v.to_bits();
    let sign = bits >> 63 == 1;
    let raw_exp = ((bits >> 52) & 0x7FF) as i32;
    let raw_mant = bits & 0xF_FFFF_FFFF_FFFF;
    if raw_exp == 0x7FF {
        // inf / nan：没有有限的二进制分解，调用方各自在前面挡掉了。
        return (0, 0, sign);
    }
    // 次正规没有隐含的 1，指数从 -1074 起；正规数的隐含 1 落在 2^52 上。
    let (mut mant, mut exp) = if raw_exp == 0 {
        (raw_mant, -1074)
    } else {
        (raw_mant | (1u64 << 52), raw_exp - 1075)
    };
    // 消掉尾数里的 2 因子。次正规也要消：`2^-1073` 仍是可表示的次正规，不消的话
    // 上面那句「`mant` 为奇数」在最小区间里就是假的（`1e-323` 的尾数是 2）。
    while mant & 1 == 0 && mant != 0 {
        mant >>= 1;
        exp += 1;
    }
    (mant, exp, sign)
}

fn pow5(k: usize) -> i128 {
    let mut n: i128 = 1;
    for _ in 0..k {
        n *= 5;
    }
    n
}

// ── 写入端：`json.dumps(..., ensure_ascii=False, indent=2, sort_keys=True)` ──────
//
// 读与写必须住在同一层：两侧共用 `Json` 这一个模型，`Float` / `Int` 的分野才能从
// 「读进来是什么」一路带到「写出去是什么」。分成两处实现，就会出现「解析时认得
// 749.0、打印时写成 749」这种只有换批才暴露的漂移。

/// 平铺字段表的写出。`docs/ARTIFACT_FACTS.json` 走这条（D147）。
///
/// 逐字节同形是硬要求：这份文件**在版本库里**（与 `web/manifest.json` 同类），格式漂一格
/// 就是一条和产物无关的 diff，下次换批时没人分得清「数字变了」还是「格式变了」。
/// 键按原始串排序（UTF-8 字节序 = python 的 str 序）；标量取最小形式；非 ASCII 原样落盘；
/// 控制字符走 `\u00xx`。
pub(crate) fn json_dump(fields: &[(String, Json)]) -> String {
    json_dump_value(&Json::Object(fields.to_vec()))
}

/// 任意形状的值原样写出 + 一个结尾换行（`crates/web/geometry-baseline.json` 走这条）。
pub(crate) fn json_dump_value(value: &Json) -> String {
    let mut out = json_dump_at(value, 0);
    out.push('\n');
    out
}

/// `indent=2` 的递归体：`depth` 是**这一层**的缩进级数，子层比它深一级。
///
/// 嵌套的缩进过去是在 `docfacts.rs` 里写死四个空格的，那对「顶层是标量表」的记录恰好
/// 正确（ARTIFACT_FACTS 的值全是标量，容器分支从没在真实树上跑到），但几何基线是
/// `tiers → 档 → views → 视图 → 选择器 → 字段` 六层，写死会一路歪。改成按深度算之后，
/// 真实基线的往返仍是逐字节相同（迁移前实测：137,651 字节，见 D152）。
fn json_dump_at(value: &Json, depth: usize) -> String {
    match value {
        Json::Null => "null".to_string(),
        Json::Bool(b) => b.to_string(),
        Json::Int(n) => n.to_string(),
        // python 的 `json` 用 `float.__repr__` 打浮点：最短往返表示，**整数值也带 `.0`**
        // （`json.dumps(1124.0)` = `'1124.0'`）。Rust 的 `{}` 是同一套最短表示，但它对
        // `1.0` 打 `1`，直接用它就把 `float` 写成了 `int`——读回来是另一个类型。
        // 所以这里走 [`py_float_repr`]（`py_str` 的浮点分支，同一个口径只允许一份）。
        // 两条越界登记在案：≥1e16 与 <1e-4 时 python 换科学计数而这里不换——几何值的量级
        // 是 0–5000 像素，跑不到。原 docfacts 那份用的是 `f.to_string()`，因 ARTIFACT_FACTS
        // 的值全是整数（实测无一个 float）而从未暴露，见 D152。
        Json::Float(f) => py_float_repr(*f),
        Json::Str(s) => json_quote(s),
        Json::Array(items) => {
            if items.is_empty() {
                return "[]".to_string();
            }
            let mut out = String::from("[\n");
            let last = items.len() - 1;
            for (i, item) in items.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                out.push_str(&json_dump_at(item, depth + 1));
                if i != last {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&pad(depth));
            out.push(']');
            out
        }
        Json::Object(entries) => {
            // `sort_keys=True`：先按 python `dict` 的口径去重（键位取首次出现、值取最后一次），
            // 再按码点序排。落盘的重复键读回来会被静默合并，不去重就是把「手改过的文件」
            // 原样写回去，下次读才是真正的那份。
            let mut rows: Vec<(&String, &Json)> = Vec::new();
            for (k, v) in entries {
                match rows.iter_mut().find(|(pk, _)| *pk == k) {
                    Some(slot) => slot.1 = v,
                    None => rows.push((k, v)),
                }
            }
            if rows.is_empty() {
                return "{}".to_string();
            }
            rows.sort_unstable_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
            let mut out = String::from("{\n");
            let last = rows.len() - 1;
            for (i, (k, v)) in rows.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                out.push_str(&json_quote(k));
                out.push_str(": ");
                out.push_str(&json_dump_at(v, depth + 1));
                if i != last {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&pad(depth));
            out.push('}');
            out
        }
    }
}

fn pad(depth: usize) -> String {
    "  ".repeat(depth)
}

/// `ensure_ascii=False` 的字符串转义：只转 `"` `\\` 与五个有短转义的控制符，其余 <0x20
/// 走 `\u00xx`（十六进制小写，与 CPython `_json.c` 同）；0x20 以上原样落盘。
fn json_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// ── repr / str：门禁「判错时会说什么」的唯一实现 ──────────────────────────────
//
// 这一对原先有三份：`auditsrc::py_repr_json`（Option 版）、`uigeom::show` / `show_repr`
// （&Json 版，容器退回类型名），以及批次 5 的 task-graph 要的 `{tid!r}`。f-string 里带不带
// `!r` 决定同一个值打成 `x` 还是 `'x'`，两份实现分叉时**两侧都能全绿**，只有人读到的报错
// 文本不一样——而那正是别人判断「这条红该不该红」的依据。与 `py_repr` / `py_str` 一样
// 登记在不变量 17 的 unique 里（见 D154）。

/// python 的 `repr(v)`：字符串带引号，list / dict 递归展开（`, ` 分隔、字典保插入序），
/// 标量走 [`Json::py_str`]（那四个 `repr` 与 `str` 同形）。缺字段按 `None` 打。
pub(crate) fn py_repr_json(v: Option<&Json>) -> String {
    match v {
        Some(Json::Str(s)) => crate::links::py_repr(s),
        Some(Json::Array(items)) => {
            let body: Vec<String> = items.iter().map(|x| py_repr_json(Some(x))).collect();
            format!("[{}]", body.join(", "))
        }
        Some(Json::Object(entries)) => {
            let body: Vec<String> = entries
                .iter()
                .map(|(k, x)| format!("{}: {}", crate::links::py_repr(k), py_repr_json(Some(x))))
                .collect();
            format!("{{{}}}", body.join(", "))
        }
        Some(other) => other.py_str().unwrap_or_else(|_| "None".to_string()),
        None => "None".to_string(),
    }
}

/// python 的 `str(v)`：字符串不带引号，其余同 [`py_repr_json`]（python 里 `str(list)` 就是
/// `repr(list)`）。不带 `!r` 的 f-string 槽位走这条。
pub(crate) fn py_str_json(v: Option<&Json>) -> String {
    match v {
        Some(Json::Str(s)) => s.clone(),
        other => py_repr_json(other),
    }
}

/// python 的真值判断：`None` / `false` / `0` / `""` / `[]` / `{}` 为假，其余为真。
///
/// 门禁里每一处 `x or default` 与 `if not x` 都走它（`check-audit-sources` 的 `fetch`、
/// task-graph 的 `external` / `deps` / `steps`）。自己写一份 `is_empty` 判空的后果是
/// 「`false` 算不算空」各写各的——python 里 `false or []` 得到 `[]`，而 `Json::Bool(false)`
/// 不是空容器，两种写法在同一份输入上会给出不同的错误条数。
pub(crate) fn truthy(v: Option<&Json>) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truthy_follows_python_not_is_empty() {
        let cases = [
            ("null", false),
            ("false", false),
            ("0", false),
            ("0.0", false),
            ("\"\"", false),
            ("[]", false),
            ("{}", false),
            ("true", true),
            ("\" \"", true),
            ("[] ", false),
        ];
        for (raw, want) in cases {
            let v = parse(raw).expect("样本应当解析");
            assert_eq!(truthy(Some(&v)), want, "truthy({raw})");
        }
        assert!(!truthy(None), "缺键在 python 的 `or` 里也是假");
    }

    #[test]
    fn scalars_and_containers_round_trip() {
        let v =
            parse(r#"{"a": 1, "b": -2.5, "c": [true, false, null], "d": "x"}"#).expect("应当解析");
        assert_eq!(v.get("a"), Some(&Json::Int(1)));
        assert_eq!(v.get("b"), Some(&Json::Float(-2.5)));
        assert_eq!(v.get("c").unwrap().as_array().unwrap().len(), 3);
        assert_eq!(
            v.get("c").unwrap().as_array().unwrap()[2],
            Json::Null,
            "null 要落成一个值而不是缺字段"
        );
        assert_eq!(v.get("d").unwrap().py_str().unwrap(), "x");
        assert_eq!(v.type_name(), "dict");
    }

    #[test]
    fn int_and_float_stay_distinct_like_python() {
        // 500 与 500.0 打印同为 `500`，但 type_name 不同；对账表靠这个区分。
        let a = parse("500").expect("顶层可以是标量");
        let b = parse("500.0").expect("应当解析");
        assert_eq!(a.type_name(), "int");
        assert_eq!(b.type_name(), "float");
        assert_ne!(a, b);
    }

    #[test]
    fn duplicate_key_last_wins() {
        let v = parse(r#"{"k": 1, "k": 2}"#).expect("应当解析");
        assert_eq!(v.get("k"), Some(&Json::Int(2)));
    }

    #[test]
    fn empty_containers_and_escapes() {
        let v = parse(r#"{"a": {}, "b": [], "c": "A\/\u0041\ud83d\ude00"}"#).expect("应当解析");
        assert_eq!(v.get("a").unwrap().type_name(), "dict");
        assert_eq!(v.get("b").unwrap().as_array().unwrap().len(), 0);
        assert_eq!(v.get("c").unwrap().py_str().unwrap(), "A/A😀");
    }

    #[test]
    fn unsupported_shapes_are_errors_not_silence() {
        // 每一条 python 接受而我们拒绝：拒绝 → 红，接受而算错 → 可能绿。所以一律 Err。
        for bad in [
            "NaN",
            "Infinity",
            "-Infinity",
            "01",
            ".5",
            "+1",
            "[1,]",
            "{'a': 1}",
            "// x\n1",
            "\"\\ud800\"",
            "\"\u{1}raw\"",
            "1 2",
            "9223372036854775808",
        ] {
            assert!(parse(bad).is_err(), "应当拒：{bad}");
        }
    }

    #[test]
    fn to_py_int_follows_int_builtin() {
        assert_eq!(Json::Int(7).to_py_int().unwrap(), 7);
        assert_eq!(Json::Bool(true).to_py_int().unwrap(), 1);
        assert_eq!(Json::Float(-2.9).to_py_int().unwrap(), -2); // int() 向零截断
        assert_eq!(Json::Str(" 12 ".to_string()).to_py_int().unwrap(), 12);
        assert_eq!(Json::Str("+7".to_string()).to_py_int().unwrap(), 7);
        assert!(Json::Str("1.5".to_string()).to_py_int().is_err());
        assert!(Json::Null.to_py_int().is_err());
    }

    #[test]
    fn py_str_json_quotes_only_under_repr() {
        // 同一个字符串，带 `!r` 与不带的两种打法；这是本对唯一被三份实现写歪过的那条。
        let s = Json::Str("T001".to_string());
        assert_eq!(py_str_json(Some(&s)), "T001");
        assert_eq!(py_repr_json(Some(&s)), "'T001'");
        // 容器：`str(list) == repr(list)`，元素递归，字典保插入序并给键加引号。
        let v = parse(r#"{"b": [1, "x"], "a": {"c": null}}"#).expect("应当解析");
        assert_eq!(py_repr_json(Some(&v)), "{'b': [1, 'x'], 'a': {'c': None}}");
        assert_eq!(py_str_json(Some(&v)), py_repr_json(Some(&v)));
        // 标量的 repr 与 str 同形；缺字段与 null 都给 None（python 的 `.get(k)`）。
        assert_eq!(py_repr_json(Some(&Json::Float(2.0))), "2.0");
        assert_eq!(py_repr_json(None), "None");
        assert_eq!(py_repr_json(Some(&Json::Null)), "None");
        assert_eq!(py_repr_json(Some(&Json::Bool(true))), "True");
    }

    #[test]
    fn py_str_matches_builtin_on_scalars() {
        assert_eq!(Json::Bool(false).py_str().unwrap(), "False");
        assert_eq!(Json::Null.py_str().unwrap(), "None");
        assert_eq!(Json::Int(-12).py_str().unwrap(), "-12");
        assert_eq!(Json::Float(2.0).py_str().unwrap(), "2.0");
        assert_eq!(Json::Float(-0.0).py_str().unwrap(), "-0.0");
        let arr = parse("[1, 2]").expect("应当解析");
        assert!(arr.py_str().is_err(), "复合值刻意不支持（方向是红）");
    }

    #[test]
    fn thousands_grouping_matches_format_spec() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1000), "1,000");
        assert_eq!(group_thousands(24397), "24,397");
        assert_eq!(group_thousands(-24397), "-24,397");
        assert_eq!(group_thousands(10767), "10,767");
        assert_eq!(group_thousands(1_000_000), "1,000,000");
    }

    /// 期望值全部抄 CPython `format(v, ".1f")` 的实测（脚本在下方注释里），不抄「四舍五入应该是……」。
    /// 两组值得说明：`12.75 / 0.25` 是**真平局**（二进制精确可表），python 取偶；
    /// `12.65 / 0.35 / 2.675` 看着像平局，其实二进制值偏离了十进制字面量，于是各自按偏离方向走。
    /// 平局走上行还是取偶，正是 `12.8%` 这类正文能不能对上 `f"{a/b*100:.1f}%"` 的分水岭。
    #[test]
    fn fixed_one_decimal_rounds_half_to_even() {
        // 真值来源：python3 -c "print(format(v, '.1f'))"，逐个跑过。
        for (v, want) in [
            (12.75f64, "12.8"), // 真平局 127.5 → 取偶 128
            (12.65, "12.7"),    // 二进制 12.6500...0355 > 12.65 → 上行
            (0.125, "0.1"),     // 1.25 个十分位，不是平局
            (0.25, "0.2"),      // 真平局 → 取偶
            (0.35, "0.3"),      // 二进制 0.3499999... < 0.35 → 下行
            (2.675, "2.7"),     // 经典陷阱的反面：这份二进制值恰好略高
            (1.005, "1.0"),
            (-0.05, "-0.1"), // 平局取偶后仍保留负号
            (2.0, "2.0"),
            (-24397.0, "-24397.0"),
            (57.2555555, "57.3"),
            (0.0, "0.0"),
            (123.456, "123.5"),
        ] {
            assert_eq!(fixed_half_even(v, 1), want, "format({v:?}, '.1f')");
        }
        assert_eq!(fixed_half_even(12.345, 2), "12.35");
        assert_eq!(fixed_half_even(0.5, 0), "0");
        assert_eq!(fixed_half_even(1.5, 0), "2");
        assert_eq!(fixed_half_even(2.5, 0), "2");
    }

    #[test]
    fn percent_g_matches_c_style_rules() {
        // 取值来自与 CPython 的逐字对拍（.workbuddy/claims-fmt.py），不是我以为。
        assert_eq!(percent_g(100000.5), "100000");
        assert_eq!(percent_g(100001.5), "100002");
        assert_eq!(percent_g(999999.5), "1e+06");
        assert_eq!(percent_g(0.125), "0.125");
        assert_eq!(percent_g(1.5e-5), "1.5e-05");
        assert_eq!(percent_g(1e-4), "0.0001");
        assert_eq!(percent_g(5e-5), "5e-05");
        assert_eq!(percent_g(12345.678), "12345.7");
        assert_eq!(percent_g(1e16), "1e+16");
        assert_eq!(percent_g(1e21), "1e+21");
        assert_eq!(percent_g(-24397.0), "-24397");
        assert_eq!(percent_g(1.999995e-7), "2e-07");
        assert_eq!(percent_g(0.0), "0");
        assert_eq!(percent_g(-0.0), "-0");
    }

    /// 分解必须无损，且尾数取到**最简**（奇数）。这两条是 `fixed_half_even` 走 i128
    /// 精确比较的前提：只要分解多带一个 2 因子，`num / den` 的平局判定就会偏移一位。
    #[test]
    fn decompose_reconstructs_the_double_exactly() {
        for v in [
            1.0f64,
            0.5,
            -2.5,
            1e-300,
            1.2345678901e10,
            2.0f64,
            5e-324, // 最小次正规（尾数天生是 1）
            1e-323, // 次正规里尾数为偶的那一类：消 2 因子后是 1 · 2^-1073
            f64::MAX,
            0.0,
            -0.0,
        ] {
            let (m, e, s) = decompose(v);
            // 不能用 `2f64.powi(e)`：它算的是 `1 / 2^(-e)`，`-e > 1024` 时分母先溢成 inf，
            // 整个乘积塌成 0——`1e-300` 正是这样被判成「分解有损」的。逐次乘 0.5 全程是
            // 2 的幂与精确乘法，不引入第二次舍入。
            let mut back = m as f64;
            for _ in 0..e.abs() {
                back *= if e > 0 { 2.0 } else { 0.5 };
            }
            let back = if s { -back } else { back };
            assert_eq!(back.to_bits(), v.to_bits(), "分解必须无损：{v}");
            // 只有 ±0 允许偶尾数（0 没有最简形式）；inf / nan 走不到这里。
            if v != 0.0 {
                assert_eq!(m % 2, 1, "尾数必须是奇数：{v} → {m} · 2^{e}");
            }
        }
    }
}
