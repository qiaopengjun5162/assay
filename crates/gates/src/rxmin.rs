//! 手写的正则**子集** —— 只覆盖 `check-headline` 那批模式真正用到的写法，零依赖。
//!
//! 为什么需要它：`check-headline` 的判据是 120 条锚点 + 7 条通用单位词 + 1 张旧值表，
//! 每条都是一个 python `re` 模式。逐条手写成匹配器（`style.rs` 那条路）在这里不成立：
//! 一百多条模式各写一份「先找什么、再跳过什么」，判据与原模式之间就再也看不出对应关系，
//! 而这道门禁的全部价值恰恰是「锚点逐字钉住那句话」。所以这里做的是**把模式原样留着**，
//! 换一个能跑它们的引擎。
//!
//! 不引 `regex` crate 的理由与 `json_min` 同源（D139）：`crates/gates` 每次 `just web`
//! 都被 trunk 的 `post_build` 钩子调起一次，多付的不是依赖树大小，而是
//! `cargo build -p assay-gates` 这一条编译单元——`regex` 会带进 `regex-syntax` /
//! `aho-corasick` / `memchr` 一串，而本门禁用到的语法只有下面这张表里的那些。
//!
//! ## 支持的语法（超出这张表一律 `Err`，绝不静默当成字面量）
//!
//! | 写法 | 语义 |
//! |---|---|
//! | 普通字符、`\.` `\*` `\|` `\{` 等转义 | 字面量 |
//! | `\d` | 整个 Unicode Nd 类（复用 `style::is_nd`，与 python 的 `\d` 逐字同） |
//! | `\D` | `\d` 的补集 |
//! | `\s` | `pyscan::is_py_space`（Unicode 空白 + `\x1c-\x1f`） |
//! | `\S` | `\s` 的补集（`headline-ok` 那条模式靠它认「理由的第一个字符不是空白」） |
//! | `\t` `\n` `\r` `\f` `\v` | 对应控制字符 |
//! | `[...]` / `[^...]` | 字符类，支持 `a-z` 范围与 `\d` `\s` `\t` `\w` |
//! | `.` | 除 `\n` 外的任意字符（`dotall` 时含 `\n`） |
//! | `^` / `$` | 行首 / 行尾（`multiline` 时按 `re.M` 口径：只认 `\n`） |
//! | `(...)` / `(?P<name>...)` / `(?:...)` | 捕获 / 命名捕获 / 非捕获 |
//! | `\|` | 交替（按书写顺序试，先匹配上的赢） |
//! | `*` `+` `?` `{n}` `{n,}` `{n,m}`，各带一个可选 `?` | 贪婪 / 懒惰 |
//! | `(?=...)` `(?!...)` `(?<!...)` | 正向 / 负向前瞻、负向后顾（后顾要求定宽） |
//! | `\w` `\W` | [`links::py_is_word`]：类别 L\* ∪ N\* ∪ `{_}`，与 python 的 `\w` 双向零差（D148） |
//! | `\b` `\B` | 词边界 / 非词边界（两侧按 `\w` 判，串首串尾算非词） |
//!
//! 刻意**不支持**、遇到就报错的：`\A` `\Z`、反向引用、占有量词、后顾里出现变长体、
//! **可能匹配空串的重复体**（`(\s*)*` 这类会死循环）、字符类里的 `\W` `\S` `\D` `\b`
//! （取反请写成 `[^…]`）。
//! 「报错」的方向永远是红：模式写不出来 → 门禁退 2 并说明是哪一条，
//! 而不是把它当成一句普通文本悄悄放过。
//!
//! ## 与 python 的三处已知差异（都登记在 D146）
//!
//! 1. **贪婪 / 懒惰的取舍点**：本引擎是回溯式的，`Split` 的两个分支按「先试哪个」表达
//!    贪婪与懒惰，与 python 的语义同向；差别只在极端模式上的回溯顺序，而本门禁的模式
//!    没有嵌套量词，两侧在真实树与自测样本上逐字相同（对账见 D146）。
//! 2. **空匹配的推进**：`find_all` 遇到空匹配后前进一格，与 `re.finditer` 同。
//! 3. **性能**：`\d[\d,]*` 这类量词在长串上最坏是平方级，本门禁的模式串都很短
//!    （最长的是 `pub\(crate\) enum Command \{(.*?)\n\}`，跑在 6 千行的 `main.rs` 上）。

use crate::links::py_is_word;
use crate::pyscan::{is_line_end, is_line_start, is_py_space};
use crate::style::is_nd;

// `\w` 的真源是 `links::py_is_word`（类别 L\* ∪ N\* ∪ `{_}`，含 crate 16.0 → 基准 17.0
// 的版本差覆盖段），这里不养第二张表：不能用 `char::is_alphanumeric()`，它比 python 多认
// 一批码点（`U+0345` 这类 Other_Alphabetic 组合标记、`U+208F` 这类符号），而
// `check-help-docs` 的 `(?<![\w-])assay\b(?![-\w])` 正是靠这一条把产物名 `assay-audit-…`
// 与命令调用分开——多认一个码点就多一次假红。`style.rs` 与 `boundary.rs` 走的是同一个
// 函数，三处对齐见 D148。

/// 模式标志：`multiline` 对应 `re.M`，`dotall` 对应 `re.S`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Flags {
    pub(crate) multiline: bool,
    pub(crate) dotall: bool,
}

impl Flags {
    /// 不带任何标志（`re.compile(pat)` 的默认）。
    pub(crate) const PLAIN: Flags = Flags {
        multiline: false,
        dotall: false,
    };
    /// `re.M`：只影响 `^` / `$`。
    pub(crate) const MULTILINE: Flags = Flags {
        multiline: true,
        dotall: false,
    };
    /// `re.S`：`$` 仍按默认口径，但 `.` 认 `\n`。
    pub(crate) const DOTALL: Flags = Flags {
        multiline: false,
        dotall: true,
    };
}

/// 字符类里的一项。`Space` / `Digit` / `Word` 是谓词而不是区间——`\s` 的集合比 Unicode
/// `White_Space` 多四个 C0 分隔符，`\d` 是整个 Nd 类，`\w` 是 L\* ∪ N\* ∪ `{_}`，
/// 三者都不能写成区间表。
#[derive(Clone, Debug)]
enum Item {
    Range(char, char),
    Space,
    Digit,
    Word,
}

#[derive(Clone, Debug)]
struct Class {
    items: Vec<Item>,
    negated: bool,
}

impl Class {
    fn matches(&self, c: char) -> bool {
        let hit = self.items.iter().any(|it| match it {
            Item::Range(a, b) => *a <= c && c <= *b,
            Item::Space => is_py_space(c),
            Item::Digit => is_nd(c),
            Item::Word => py_is_word(c),
        });
        hit != self.negated
    }
}

/// 语法树。编译成指令序列后就不再需要它，只有前缀 / 首原子两个预筛会读它。
#[derive(Clone, Debug)]
enum Node {
    Char(char),
    Any,
    Class(Class),
    Concat(Vec<Node>),
    Alt(Vec<Node>),
    Group(usize, Box<Node>),
    Repeat {
        node: Box<Node>,
        min: u32,
        max: u32,
        greedy: bool,
    },
    LineStart,
    LineEnd,
    /// `\b`（`false`）/ `\B`（`true`）：零宽，按两侧是不是 `\w` 判。
    WordBoundary(bool),
    Look {
        node: Box<Node>,
        behind: bool,
        negative: bool,
    },
}

/// 无限重复的上界。
const INF: u32 = u32::MAX;

/// 指令序列。回溯用显式栈（`Split` 把另一支连同捕获快照压栈），不用闭包续延——
/// 续延写法在 Rust 里要把 `&mut dyn FnMut` 一层层传下去，递归深度一大就撞借用检查，
/// 而这里要的是「一眼看得懂它怎么回溯」。
#[derive(Clone, Debug)]
enum Op {
    Char(char),
    Any,
    Class(Class),
    /// 先试 `a`，失败再试 `b`。
    Split(usize, usize),
    Jmp(usize),
    /// 把当前下标记进捕获槽（`2*i` 是组 `i` 的起点，`2*i+1` 是终点）。
    Save(usize),
    LineStart,
    LineEnd,
    WordBoundary(bool),
    Look {
        prog: Vec<Op>,
        behind: bool,
        negative: bool,
        width: usize,
    },
    Match,
}

/// 一次命中：`start` / `end` 是整串下标（码点下标，与 python 的 `Match` 同口径）。
#[derive(Clone, Debug)]
pub(crate) struct Match {
    pub(crate) start: usize,
    pub(crate) end: usize,
    slots: Vec<usize>,
}

/// 首原子预筛：模式第一个必须消费的字符是什么。
#[derive(Clone, Debug)]
enum First {
    Char(char),
    Class(Class),
}

impl First {
    fn matches(&self, c: char) -> bool {
        match self {
            First::Char(x) => *x == c,
            First::Class(cl) => cl.matches(c),
        }
    }
}

/// 编译好的模式。
#[derive(Clone, Debug)]
pub(crate) struct Regex {
    prog: Vec<Op>,
    ngroups: usize,
    names: Vec<(String, usize)>,
    prefix: Option<Vec<char>>,
    first: Option<First>,
    flags: Flags,
}

/// 把字面量转义成模式（对齐 `re.escape`：数字与逗号不动，其余元字符加反斜杠）。
pub(crate) fn escape_literal(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(
            c,
            '\\' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '^' | '$'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
    ngroups: usize,
    names: Vec<(String, usize)>,
}

enum ClassAtom {
    Char(char),
    Space,
    Digit,
    Word,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn eat_str(&mut self, lit: &str) -> bool {
        let want: Vec<char> = lit.chars().collect();
        if self.s.len() >= self.i + want.len() && self.s[self.i..self.i + want.len()] == want[..] {
            self.i += want.len();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> Result<(), String> {
        match self.peek() {
            Some(x) if x == c => {
                self.i += 1;
                Ok(())
            }
            Some(x) => Err(format!("期望 `{c}`，实际是 `{x}`（位置 {}）", self.i)),
            None => Err(format!("模式意外结束，缺 `{c}`")),
        }
    }

    fn take_until(&mut self, stop: char) -> Result<String, String> {
        let start = self.i;
        while let Some(c) = self.peek() {
            if c == stop {
                let name: String = self.s[start..self.i].iter().collect();
                self.i += 1;
                if name.is_empty() {
                    return Err("命名组的名字是空的".to_string());
                }
                return Ok(name);
            }
            self.i += 1;
        }
        Err(format!("没等到 `{stop}`"))
    }

    fn parse_alt(&mut self) -> Result<Node, String> {
        let mut branches = vec![self.parse_concat()?];
        while self.peek() == Some('|') {
            self.i += 1;
            branches.push(self.parse_concat()?);
        }
        Ok(if branches.len() == 1 {
            branches.pop().expect("刚压进去一条")
        } else {
            Node::Alt(branches)
        })
    }

    fn parse_concat(&mut self) -> Result<Node, String> {
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let atom = self.parse_atom()?;
            items.push(self.parse_quantifier(atom)?);
        }
        Ok(match items.len() {
            0 => Node::Concat(Vec::new()),
            1 => items.pop().expect("刚压进去一条"),
            _ => Node::Concat(items),
        })
    }

    fn parse_atom(&mut self) -> Result<Node, String> {
        let c = self.peek().ok_or_else(|| "模式意外结束".to_string())?;
        self.i += 1;
        match c {
            '(' => {
                if self.eat_str("?P<") {
                    let name = self.take_until('>')?;
                    self.ngroups += 1;
                    let idx = self.ngroups;
                    self.names.push((name, idx));
                    let inner = self.parse_alt()?;
                    self.expect(')')?;
                    Ok(Node::Group(idx, Box::new(inner)))
                } else if self.eat_str("?<!") {
                    let inner = self.parse_alt()?;
                    self.expect(')')?;
                    Ok(Node::Look {
                        node: Box::new(inner),
                        behind: true,
                        negative: true,
                    })
                } else if self.eat_str("?=") {
                    let inner = self.parse_alt()?;
                    self.expect(')')?;
                    Ok(Node::Look {
                        node: Box::new(inner),
                        behind: false,
                        negative: false,
                    })
                } else if self.eat_str("?!") {
                    let inner = self.parse_alt()?;
                    self.expect(')')?;
                    Ok(Node::Look {
                        node: Box::new(inner),
                        behind: false,
                        negative: true,
                    })
                } else if self.eat_str("?:") {
                    let inner = self.parse_alt()?;
                    self.expect(')')?;
                    Ok(inner)
                } else if self.peek() == Some('?') {
                    Err(
                        "不支持的分组语法（只认 (?P<name>…)、(?:…)、(?=…)、(?!…)、(?<!…)）"
                            .to_string(),
                    )
                } else {
                    self.ngroups += 1;
                    let idx = self.ngroups;
                    let inner = self.parse_alt()?;
                    self.expect(')')?;
                    Ok(Node::Group(idx, Box::new(inner)))
                }
            }
            '[' => self.parse_class(),
            '.' => Ok(Node::Any),
            '^' => Ok(Node::LineStart),
            '$' => Ok(Node::LineEnd),
            '\\' => self.parse_escape(),
            ')' => Err("多余的 `)`".to_string()),
            '*' | '+' | '?' | '{' => Err(format!("量词 `{c}` 前面没有可重复的原子")),
            _ => Ok(Node::Char(c)),
        }
    }

    fn parse_quantifier(&mut self, atom: Node) -> Result<Node, String> {
        let (min, max) = match self.peek() {
            Some('*') => {
                self.i += 1;
                (0, INF)
            }
            Some('+') => {
                self.i += 1;
                (1, INF)
            }
            Some('?') => {
                self.i += 1;
                (0, 1)
            }
            Some('{') => self.parse_braces()?,
            _ => return Ok(atom),
        };
        let mut greedy = true;
        if self.peek() == Some('?') {
            self.i += 1;
            greedy = false;
        } else if self.peek() == Some('+') {
            return Err("不支持占有量词".to_string());
        }
        if can_be_empty(&atom) {
            return Err("重复体可能匹配空串（会死循环），本子集不支持".to_string());
        }
        Ok(Node::Repeat {
            node: Box::new(atom),
            min,
            max,
            greedy,
        })
    }

    fn parse_braces(&mut self) -> Result<(u32, u32), String> {
        // 已经看到 `{`。
        self.i += 1;
        let mut lo = String::new();
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            lo.push(self.s[self.i]);
            self.i += 1;
        }
        if lo.is_empty() {
            return Err("`{` 后面不是量词（本子集要求写全 {n} / {n,} / {n,m}）".to_string());
        }
        let min: u32 = lo.parse().map_err(|_| "量词下界溢出".to_string())?;
        let max = match self.peek() {
            Some('}') => {
                self.i += 1;
                min
            }
            Some(',') => {
                self.i += 1;
                let mut hi = String::new();
                while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                    hi.push(self.s[self.i]);
                    self.i += 1;
                }
                self.expect('}')?;
                if hi.is_empty() {
                    INF
                } else {
                    hi.parse().map_err(|_| "量词上界溢出".to_string())?
                }
            }
            _ => return Err("量词没有闭合的 `}`".to_string()),
        };
        if max < min {
            return Err("量词上界小于下界".to_string());
        }
        Ok((min, max))
    }

    fn parse_escape(&mut self) -> Result<Node, String> {
        let c = self
            .peek()
            .ok_or_else(|| "模式以孤立的 `\\` 结尾".to_string())?;
        self.i += 1;
        Ok(match c {
            'd' => Node::Class(Class {
                items: vec![Item::Digit],
                negated: false,
            }),
            'D' => Node::Class(Class {
                items: vec![Item::Digit],
                negated: true,
            }),
            's' => Node::Class(Class {
                items: vec![Item::Space],
                negated: false,
            }),
            'S' => Node::Class(Class {
                items: vec![Item::Space],
                negated: true,
            }),
            't' => Node::Char('\t'),
            'n' => Node::Char('\n'),
            'r' => Node::Char('\r'),
            'f' => Node::Char('\u{c}'),
            'v' => Node::Char('\u{b}'),
            'w' => Node::Class(Class {
                items: vec![Item::Word],
                negated: false,
            }),
            'W' => Node::Class(Class {
                items: vec![Item::Word],
                negated: true,
            }),
            'b' => Node::WordBoundary(false),
            'B' => Node::WordBoundary(true),
            'A' | 'Z' => {
                return Err(format!(
                    "不支持的转义 `\\{c}`（本子集只认 \\d \\D \\s \\S \\w \\W \\b \\B 与字面转义）"
                ))
            }
            '0'..='9' => return Err("不支持反向引用".to_string()),
            _ => Node::Char(c),
        })
    }

    fn class_escape(&mut self) -> Result<ClassAtom, String> {
        let c = self
            .peek()
            .ok_or_else(|| "字符类以孤立的 `\\` 结尾".to_string())?;
        self.i += 1;
        Ok(match c {
            'd' => ClassAtom::Digit,
            's' => ClassAtom::Space,
            'w' => ClassAtom::Word,
            't' => ClassAtom::Char('\t'),
            'n' => ClassAtom::Char('\n'),
            'r' => ClassAtom::Char('\r'),
            // 类里取反的写法是 `[^…]`：`[\S]` 在 python 里等价于 `[^\s]`，但 Item 没有
            // 「带取反的谓词」这一种，硬塞进来会让 `Class::matches` 的取反语义被用两次。
            'W' | 'b' | 'S' | 'D' => {
                return Err(format!("字符类里不支持 `\\{c}`（取反请写成 `[^…]`）"))
            }
            _ => ClassAtom::Char(c),
        })
    }

    fn parse_class(&mut self) -> Result<Node, String> {
        // 已经看到 `[`。
        let mut negated = false;
        if self.peek() == Some('^') {
            self.i += 1;
            negated = true;
        }
        let mut items = Vec::new();
        let mut first = true;
        loop {
            let Some(c) = self.peek() else {
                return Err("字符类没有闭合的 `]`".to_string());
            };
            if c == ']' && !first {
                self.i += 1;
                break;
            }
            first = false;
            self.i += 1;
            let lo = if c == '\\' {
                self.class_escape()?
            } else {
                ClassAtom::Char(c)
            };
            let range_hi =
                if self.peek() == Some('-') && self.s.get(self.i + 1).is_some_and(|c| *c != ']') {
                    self.i += 1;
                    let hc = self
                        .peek()
                        .ok_or_else(|| "字符类里的范围缺右端".to_string())?;
                    self.i += 1;
                    Some(if hc == '\\' {
                        self.class_escape()?
                    } else {
                        ClassAtom::Char(hc)
                    })
                } else {
                    None
                };
            match (lo, range_hi) {
                (ClassAtom::Char(a), Some(ClassAtom::Char(b))) => items.push(Item::Range(a, b)),
                (_, Some(_)) => {
                    return Err("字符类范围的两端必须是普通字符".to_string());
                }
                (ClassAtom::Char(a), None) => items.push(Item::Range(a, a)),
                (ClassAtom::Space, None) => items.push(Item::Space),
                (ClassAtom::Digit, None) => items.push(Item::Digit),
                (ClassAtom::Word, None) => items.push(Item::Word),
            }
        }
        Ok(Node::Class(Class { items, negated }))
    }
}

fn can_be_empty(node: &Node) -> bool {
    match node {
        Node::Char(_) | Node::Any | Node::Class(_) => false,
        Node::Concat(items) => items.iter().all(can_be_empty),
        Node::Alt(branches) => branches.iter().any(can_be_empty),
        Node::Group(_, inner) => can_be_empty(inner),
        Node::Repeat { node, min, .. } => *min == 0 || can_be_empty(node),
        Node::LineStart | Node::LineEnd | Node::WordBoundary(_) | Node::Look { .. } => true,
    }
}

/// 定宽宽度；变长返回 `None`（后顾要求定宽）。
fn fixed_width(node: &Node) -> Option<usize> {
    match node {
        Node::Char(_) | Node::Any | Node::Class(_) => Some(1),
        Node::Concat(items) => {
            let mut total = 0usize;
            for it in items {
                total += fixed_width(it)?;
            }
            Some(total)
        }
        Node::Alt(branches) => {
            let mut w = None;
            for b in branches {
                let bw = fixed_width(b)?;
                match w {
                    None => w = Some(bw),
                    Some(prev) if prev == bw => {}
                    Some(_) => return None,
                }
            }
            w
        }
        Node::Group(_, inner) => fixed_width(inner),
        Node::Repeat { node, min, max, .. } => {
            if min != max {
                return None;
            }
            fixed_width(node)?.checked_mul(*min as usize)
        }
        Node::LineStart | Node::LineEnd | Node::WordBoundary(_) | Node::Look { .. } => Some(0),
    }
}

fn emit(node: &Node, prog: &mut Vec<Op>) -> Result<(), String> {
    match node {
        Node::Char(c) => prog.push(Op::Char(*c)),
        Node::Any => prog.push(Op::Any),
        Node::Class(cl) => prog.push(Op::Class(cl.clone())),
        Node::Concat(items) => {
            for it in items {
                emit(it, prog)?;
            }
        }
        Node::Alt(branches) => {
            let mut jumps = Vec::new();
            for (k, b) in branches.iter().enumerate() {
                if k + 1 == branches.len() {
                    emit(b, prog)?;
                } else {
                    let split = prog.len();
                    prog.push(Op::Split(0, 0));
                    let body = prog.len();
                    emit(b, prog)?;
                    let jmp = prog.len();
                    prog.push(Op::Jmp(0));
                    jumps.push(jmp);
                    let next = prog.len();
                    prog[split] = Op::Split(body, next);
                }
            }
            let end = prog.len();
            for j in jumps {
                prog[j] = Op::Jmp(end);
            }
        }
        Node::Group(idx, inner) => {
            prog.push(Op::Save(2 * idx - 2));
            emit(inner, prog)?;
            prog.push(Op::Save(2 * idx - 1));
        }
        Node::Repeat {
            node: body,
            min,
            max,
            greedy,
        } => {
            let emit_star = |prog: &mut Vec<Op>| -> Result<(), String> {
                let split = prog.len();
                prog.push(Op::Split(0, 0));
                let body_at = prog.len();
                emit(body, prog)?;
                prog.push(Op::Jmp(split));
                let after = prog.len();
                prog[split] = if *greedy {
                    Op::Split(body_at, after)
                } else {
                    Op::Split(after, body_at)
                };
                Ok(())
            };
            if *max == INF {
                // 前 min-1 次是确定的复制，剩下的交给 `+`（至少一次）或 `*`。
                for _ in 0..min.saturating_sub(1) {
                    emit(body, prog)?;
                }
                if *min == 0 {
                    emit_star(prog)?;
                } else {
                    let body_at = prog.len();
                    emit(body, prog)?;
                    let split = prog.len();
                    prog.push(Op::Split(0, 0));
                    let after = prog.len();
                    prog[split] = if *greedy {
                        Op::Split(body_at, after)
                    } else {
                        Op::Split(after, body_at)
                    };
                }
            } else {
                for _ in 0..*min {
                    emit(body, prog)?;
                }
                for _ in *min..*max {
                    let split = prog.len();
                    prog.push(Op::Split(0, 0));
                    let body_at = prog.len();
                    emit(body, prog)?;
                    let after = prog.len();
                    prog[split] = if *greedy {
                        Op::Split(body_at, after)
                    } else {
                        Op::Split(after, body_at)
                    };
                }
            }
        }
        Node::LineStart => prog.push(Op::LineStart),
        Node::LineEnd => prog.push(Op::LineEnd),
        Node::WordBoundary(neg) => prog.push(Op::WordBoundary(*neg)),
        Node::Look {
            node: inner,
            behind,
            negative,
        } => {
            let width = if *behind {
                fixed_width(inner).ok_or_else(|| "后顾断言里的模式必须是定宽的".to_string())?
            } else {
                0
            };
            let mut sub = Vec::new();
            emit(inner, &mut sub)?;
            sub.push(Op::Match);
            prog.push(Op::Look {
                prog: sub,
                behind: *behind,
                negative: *negative,
                width,
            });
        }
    }
    Ok(())
}

fn first_atom(node: &Node) -> Option<First> {
    match node {
        Node::Char(c) => Some(First::Char(*c)),
        Node::Class(cl) => Some(First::Class(cl.clone())),
        Node::Group(_, inner) => first_atom(inner),
        Node::Concat(items) => {
            for it in items {
                match it {
                    // 零宽断言不消费字符：往后找第一个真正消费的原子。量词与选择不能跳
                    // （`(?:a)+b` 的第一个原子是 `a`，跳过去会漏命中）。
                    Node::Look { .. } | Node::LineStart | Node::LineEnd | Node::WordBoundary(_) => {
                        continue
                    }
                    other => return first_atom(other),
                }
            }
            None
        }
        _ => None,
    }
}

/// 模式开头那一串**必须逐字出现**的字面量，用来做预筛（少跑绝大多数起点）。
///
/// 只认开头的连续 `Char`；遇到量词、选择、字符类就停——那些位置可能不消费字符，
/// 拿它们当预筛会漏掉真实起点。宁可少筛一点，也不能筛错。
///
/// 零宽断言（`^` / `$` / 前后顾）不消费字符，跳过它之后面的字面量照样必须逐字出现；
/// 分组恰好匹配一次，可以进去取它的开头。旧值表那 360 趟全文档扫描全靠这一条：
/// `(?<![\d,])24,322(?![\d,])` 以前因为开头的后顾而没有预筛，每个下标都要起一次匹配机
/// （实测真树 6.3s，预筛生效后回到亚秒）。
fn literal_prefix(node: &Node) -> Option<Vec<char>> {
    /// 返回「这个节点已走完」；走不完就停，已收集的那截仍是合法前缀。
    fn walk(node: &Node, out: &mut Vec<char>) -> bool {
        match node {
            Node::Char(c) => {
                out.push(*c);
                true
            }
            Node::Concat(items) => items.iter().all(|it| walk(it, out)),
            Node::Group(_, inner) => walk(inner, out),
            Node::Look { .. } | Node::LineStart | Node::LineEnd | Node::WordBoundary(_) => true,
            _ => false,
        }
    }
    let mut out = Vec::new();
    walk(node, &mut out);
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn at_line_start(chs: &[char], pos: usize, multiline: bool) -> bool {
    if multiline {
        is_line_start(chs, pos)
    } else {
        pos == 0
    }
}

fn at_line_end(chs: &[char], pos: usize, multiline: bool) -> bool {
    if multiline {
        is_line_end(chs, pos)
    } else {
        pos == chs.len() || (pos + 1 == chs.len() && chs[pos] == '\n')
    }
}

fn run(
    prog: &[Op],
    chs: &[char],
    start: usize,
    nslots: usize,
    want_end: Option<usize>,
    flags: Flags,
) -> Option<(usize, Vec<usize>)> {
    let mut stack: Vec<(usize, usize, Vec<usize>)> = Vec::new();
    stack.push((0, start, vec![usize::MAX; nslots]));
    while let Some((mut pc, mut pos, mut caps)) = stack.pop() {
        // 指令走到头（或任何一支失败）就回到栈里取下一个候选起点；
        // `while let` 与原来的 `loop` + `let … else break` 同义，只是少一层嵌套。
        while let Some(op) = prog.get(pc) {
            match op {
                Op::Char(c) => {
                    if pos < chs.len() && chs[pos] == *c {
                        pos += 1;
                        pc += 1;
                    } else {
                        break;
                    }
                }
                Op::Any => {
                    if pos < chs.len() && (flags.dotall || chs[pos] != '\n') {
                        pos += 1;
                        pc += 1;
                    } else {
                        break;
                    }
                }
                Op::Class(cl) => {
                    if pos < chs.len() && cl.matches(chs[pos]) {
                        pos += 1;
                        pc += 1;
                    } else {
                        break;
                    }
                }
                Op::Save(slot) => {
                    caps[*slot] = pos;
                    pc += 1;
                }
                Op::Jmp(target) => pc = *target,
                Op::Split(a, b) => {
                    stack.push((*b, pos, caps.clone()));
                    pc = *a;
                }
                Op::LineStart => {
                    if at_line_start(chs, pos, flags.multiline) {
                        pc += 1;
                    } else {
                        break;
                    }
                }
                Op::LineEnd => {
                    if at_line_end(chs, pos, flags.multiline) {
                        pc += 1;
                    } else {
                        break;
                    }
                }
                Op::WordBoundary(neg) => {
                    // python 的 `\b`：前后两个字符「是不是 \w」不同即边界；串首串尾算非词。
                    let before = pos > 0 && py_is_word(chs[pos - 1]);
                    let after = pos < chs.len() && py_is_word(chs[pos]);
                    if (before != after) != *neg {
                        pc += 1;
                    } else {
                        break;
                    }
                }
                Op::Look {
                    prog: sub,
                    behind,
                    negative,
                    width,
                } => {
                    let hit = if *behind {
                        if pos < *width {
                            false
                        } else {
                            run(sub, chs, pos - width, 0, Some(pos), flags).is_some()
                        }
                    } else {
                        run(sub, chs, pos, 0, None, flags).is_some()
                    };
                    if hit != *negative {
                        pc += 1;
                    } else {
                        break;
                    }
                }
                Op::Match => {
                    if want_end.is_none_or(|w| w == pos) {
                        return Some((pos, caps));
                    }
                    break;
                }
            }
        }
    }
    None
}

fn find_sub(chs: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || needle.len() > chs.len() {
        return None;
    }
    let last = chs.len() - needle.len();
    let mut i = from;
    while i <= last {
        if chs[i..i + needle.len()] == needle[..] {
            return Some(i);
        }
        i += 1;
    }
    None
}

impl Regex {
    /// 编译一个模式。失败 = 这条模式用了本子集不认的写法，调用方据此退 2。
    pub(crate) fn compile(pattern: &str, flags: Flags) -> Result<Regex, String> {
        let s: Vec<char> = pattern.chars().collect();
        let mut p = Parser {
            s: &s,
            i: 0,
            ngroups: 0,
            names: Vec::new(),
        };
        let node = p
            .parse_alt()
            .map_err(|e| format!("模式 `{pattern}` 编译失败：{e}"))?;
        if p.i != s.len() {
            return Err(format!(
                "模式 `{pattern}` 编译失败：尾部有多余内容（位置 {}）",
                p.i
            ));
        }
        let mut prog = Vec::new();
        emit(&node, &mut prog).map_err(|e| format!("模式 `{pattern}` 编译失败：{e}"))?;
        prog.push(Op::Match);
        Ok(Regex {
            ngroups: p.ngroups,
            names: p.names,
            prefix: literal_prefix(&node),
            first: first_atom(&node),
            prog,
            flags,
        })
    }

    /// 命名组，**按模式里的书写顺序**（python `groupdict()` 的顺序）。
    pub(crate) fn names(&self) -> &[(String, usize)] {
        &self.names
    }

    /// 从 `from` 起找第一个命中（`re.search` 的语义）。
    pub(crate) fn find_from(&self, chs: &[char], from: usize) -> Option<Match> {
        let mut s = from;
        loop {
            if s > chs.len() {
                return None;
            }
            match &self.prefix {
                Some(p) => {
                    s = find_sub(chs, p, s)?;
                }
                None => {
                    if let Some(f) = &self.first {
                        while s < chs.len() && !f.matches(chs[s]) {
                            s += 1;
                        }
                        if s >= chs.len() {
                            return None;
                        }
                    }
                }
            }
            if let Some((end, slots)) = run(&self.prog, chs, s, self.ngroups * 2, None, self.flags)
            {
                return Some(Match {
                    start: s,
                    end,
                    slots,
                });
            }
            s += 1;
        }
    }

    /// 全部不重叠命中（`re.finditer` 的语义；空匹配后前进一格）。
    pub(crate) fn find_all(&self, chs: &[char]) -> Vec<Match> {
        let mut out = Vec::new();
        let mut from = 0usize;
        while let Some(m) = self.find_from(chs, from) {
            let next = if m.end > m.start { m.end } else { m.start + 1 };
            out.push(m);
            if next > chs.len() {
                break;
            }
            from = next;
        }
        out
    }

    /// 命中条数（`len(re.findall(...))`）。
    pub(crate) fn count(&self, chs: &[char]) -> usize {
        self.find_all(chs).len()
    }

    /// 第 `idx` 组（1 起）的下标区间；没参与匹配时 `None`。
    pub(crate) fn group_range(&self, m: &Match, idx: usize) -> Option<(usize, usize)> {
        if idx == 0 || idx > self.ngroups {
            return None;
        }
        let a = *m.slots.get(2 * idx - 2)?;
        let b = *m.slots.get(2 * idx - 1)?;
        if a == usize::MAX || b == usize::MAX {
            None
        } else {
            Some((a, b))
        }
    }

    pub(crate) fn group_string(&self, chs: &[char], m: &Match, idx: usize) -> Option<String> {
        if idx == 0 {
            return Some(chs[m.start..m.end].iter().collect());
        }
        self.group_range(m, idx)
            .map(|(a, b)| chs[a..b].iter().collect())
    }

    pub(crate) fn group_start(&self, m: &Match, idx: usize) -> Option<usize> {
        self.group_range(m, idx).map(|(a, _)| a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chs(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn literal_and_number_patterns_match_like_python() {
        let re = Regex::compile(r"给浙江 (?P<audited>\d[\d,]*) 个数据集", Flags::PLAIN)
            .expect("应当编译");
        let text = chs("给浙江 24,397 个数据集做了一次测评");
        let m = re.find_from(&text, 0).expect("应当命中");
        assert_eq!(re.group_string(&text, &m, 1).as_deref(), Some("24,397"));
        // 整段从串首开始（`给浙江 ` 四个码点），命名组从第 5 个开始。
        assert_eq!(m.start, 0);
        assert_eq!(re.group_start(&m, 1), Some(4));
        // 贪婪吃掉逗号与数字，不会停在 `24`；` 个数据集` 那五个字也在整段里。
        assert_eq!(m.end, 4 + "24,397 个数据集".chars().count());
    }

    #[test]
    fn group_order_follows_the_pattern_not_the_lookup() {
        let re = Regex::compile(
            r"(?P<a>\d+) 体检 / (?P<b>\d+) 超 / (?P<c>\d+) 声明不符",
            Flags::PLAIN,
        )
        .expect("应当编译");
        let names: Vec<&str> = re.names().iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["a", "b", "c"]);
        let text = chs("1 体检 / 2 超 / 3 声明不符");
        let m = re.find_from(&text, 0).expect("应当命中");
        assert_eq!(re.group_string(&text, &m, 2).as_deref(), Some("2"));
    }

    #[test]
    fn lazy_dot_stops_at_the_first_terminator() {
        let re = Regex::compile(r"enum Command \{(.*?)\n\}", Flags::DOTALL).expect("应当编译");
        let text = chs("enum Command {\n    A,\n}\nenum Other {\n}\n");
        let m = re.find_from(&text, 0).expect("应当命中");
        assert_eq!(re.group_string(&text, &m, 1).as_deref(), Some("\n    A,"));
    }

    #[test]
    fn multiline_anchors_only_know_newline() {
        let re = Regex::compile(r"^theorem ", Flags::MULTILINE).expect("应当编译");
        assert_eq!(re.count(&chs("theorem a\nx theorem b\ntheorem c")), 2);
        // `\f` 切行但不是 `re.M` 的行首。
        assert_eq!(re.count(&chs("theorem a\u{c}theorem b")), 1);
        let plain = Regex::compile(r"^theorem ", Flags::PLAIN).expect("应当编译");
        assert_eq!(plain.count(&chs("x\ntheorem a")), 0);
    }

    #[test]
    fn dollar_without_multiline_allows_a_trailing_newline() {
        let re = Regex::compile(r"abc$", Flags::PLAIN).expect("应当编译");
        assert_eq!(re.count(&chs("abc\n")), 1);
        assert_eq!(re.count(&chs("abc\nx")), 0);
    }

    #[test]
    fn lookbehind_and_lookahead_guard_number_boundaries() {
        let re = Regex::compile(r"(?<![\d,])24,322(?![\d,])", Flags::PLAIN).expect("应当编译");
        assert_eq!(re.count(&chs("共 24,322 条")), 1);
        assert_eq!(re.count(&chs("共 124,322 条")), 0);
        assert_eq!(re.count(&chs("共 24,3229 条")), 0);
        assert_eq!(re.count(&chs("共 24,322, 条")), 0);
    }

    #[test]
    fn classes_alternation_and_quantifiers() {
        let re = Regex::compile(r"^[ \t]{4}[A-Z][A-Za-z0-9]*[ \t]*[!,{]", Flags::MULTILINE)
            .expect("应当编译");
        assert_eq!(re.count(&chs("    Audit,\n    Report {\n     Bad,\n")), 2);
        let alt = Regex::compile(r"^\s*#\[tokio::test\]|^\s*#\[test\]", Flags::MULTILINE)
            .expect("应当编译");
        assert_eq!(alt.count(&chs("#[test]\n  #[tokio::test]\n#[ignore]\n")), 2);
        let neg = Regex::compile(r#"^gates\s*:=\s*"([^"]+)""#, Flags::MULTILINE).expect("应当编译");
        let text = chs("gates := \"fmt clippy test\"\n");
        let m = neg.find_from(&text, 0).expect("应当命中");
        assert_eq!(re_group(&neg, &text, &m), "fmt clippy test");
    }

    fn re_group(re: &Regex, text: &[char], m: &Match) -> String {
        re.group_string(text, m, 1).expect("第 1 组应当存在")
    }

    #[test]
    fn nd_digits_and_py_space_are_the_python_sets() {
        let re = Regex::compile(r"\d[\d,]*", Flags::PLAIN).expect("应当编译");
        // 全角数字也是 `\d`（python 的 `\d` 认整个 Nd 类）。
        let text = chs("共 24３97 条");
        let m = re.find_from(&text, 0).expect("应当命中");
        assert_eq!(re.group_string(&text, &m, 0).as_deref(), Some("24３97"));
        let ws = Regex::compile(r"a\s*b", Flags::PLAIN).expect("应当编译");
        assert_eq!(ws.count(&chs("a\u{1c}b")), 1);
    }

    #[test]
    fn find_all_is_non_overlapping_and_advances_past_empty_matches() {
        let re = Regex::compile(r"a+", Flags::PLAIN).expect("应当编译");
        let hits = re.find_all(&chs("aa b aaa"));
        let got: Vec<(usize, usize)> = hits.iter().map(|m| (m.start, m.end)).collect();
        assert_eq!(got, vec![(0, 2), (5, 8)]);
        let empty = Regex::compile(r"x*", Flags::PLAIN).expect("应当编译");
        // 空匹配也要前进，否则死循环；python 的 finditer 同样前进一格。
        assert_eq!(empty.find_all(&chs("ab")).len(), 3);
    }

    #[test]
    fn unsupported_syntax_is_an_error_not_a_silent_literal() {
        for pat in [
            r"\Afoo",
            r"foo\Z",
            r"(a*)*",
            r"(?<=a+)b",
            r"a{",
            r"a++",
            r"(?P<n>a)(?P<n>b)",
            r"a)",
            r"[\W]",
            r"[\b]",
        ] {
            let res = Regex::compile(pat, Flags::PLAIN);
            // 最后一个（重复组名）python 也接受，这里只钉「不认识的语法不静默」：
            // 允许通过的必须真的能用，所以单独判。
            if pat == r"(?P<n>a)(?P<n>b)" {
                assert!(res.is_ok(), "{pat} 应当能编译");
            } else {
                assert!(res.is_err(), "{pat} 应当报错");
            }
        }
    }

    #[test]
    fn prefix_prefilter_does_not_lose_a_later_hit() {
        let re = Regex::compile(r"共 (\d+) 条", Flags::PLAIN).expect("应当编译");
        // 第一处 `共` 后面不是数字，第二处才是：预筛不能因为第一处失败就收工。
        let hits = re.find_all(&chs("共 条，共 12 条，共 34 条"));
        let got: Vec<String> = hits
            .iter()
            .map(|m| {
                re.group_string(&chs("共 条，共 12 条，共 34 条"), m, 1)
                    .expect("组")
            })
            .collect();
        assert_eq!(got, vec!["12".to_string(), "34".to_string()]);
    }

    #[test]
    fn prefix_prefilter_sees_through_zero_width_assertions() {
        // 旧值表那类模式：`(?<![\d,])24,322(?![\d,])`。以前因为开头是后顾就没有预筛，
        // 360 趟全文档扫描每个下标都要起一次匹配机（真树 6.3s）。
        let re = Regex::compile(r"(?<![\d,])24,322(?![\d,])", Flags::PLAIN).expect("应当编译");
        let text = chs("共 24,322 条；另有 124,322 与 24,3221");
        let hits = re.find_all(&text);
        // 预筛跳过零宽断言之后，后顾与前顾照样由匹配机判：前后有数字的那两处不能算。
        assert_eq!(hits.len(), 1);
        assert_eq!(
            re.group_string(&text, &hits[0], 0).as_deref(),
            Some("24,322")
        );
    }

    #[test]
    fn escape_literal_matches_re_escape_for_digits_and_commas() {
        assert_eq!(escape_literal("24,322"), "24,322");
        assert_eq!(escape_literal("a.b*c"), r"a\.b\*c");
    }

    #[test]
    fn negated_shorthands_are_the_complement_of_the_python_sets() {
        // `headline-ok` 那条模式靠 `\S` 认「理由的第一个字符不是空白」，
        // 少认一个 C0 分隔符就会把 `\x1c理由` 当成「没写理由」——放行标注静默失效。
        let re = Regex::compile(r"<!--\s*headline-ok\s*:\s*(\S.*?)\s*-->", Flags::PLAIN)
            .expect("应当编译");
        let text = chs("<!--headline-ok: 上一批的实测值-->");
        let m = re.find_from(&text, 0).expect("应当命中");
        assert_eq!(
            re.group_string(&text, &m, 1).as_deref(),
            Some("上一批的实测值")
        );
        let nd = Regex::compile(r"\D+", Flags::PLAIN).expect("应当编译");
        // 两侧数字夹着的一段：`\D+` 只命中 `ab`，所以是 1 而不是 2。
        assert_eq!(nd.count(&chs("12ab34")), 1);
        assert!(Regex::compile(r"[\S]", Flags::PLAIN).is_err());
    }

    /// `\w` 必须是 python 的集合（L\* ∪ N\* ∪ `{_}`），不是 `char::is_alphanumeric()`。
    ///
    /// `check-help-docs` 的 `(?<![\w-])assay\b(?![-\w])` 靠它把产物名 `assay-audit-…`
    /// 与命令调用分开：换成 Rust 谓词会多认一批码点，那类写法就成了一次假红。
    #[test]
    fn word_class_is_the_python_set_not_rust_alphanumeric() {
        let w = Regex::compile(r"^\w$", Flags::PLAIN).expect("应当编译");
        assert_eq!(w.count(&chs("\u{4e00}")), 1, "汉字是 L*");
        assert_eq!(w.count(&chs("_")), 1, "下划线算 \\w，但不算 isalnum");
        assert_eq!(w.count(&chs("\u{2460}")), 1, "①（No）");
        assert_eq!(
            w.count(&chs("\u{323B0}")),
            1,
            "17.0 新增汉字靠 ALNUM_HOLES 补上"
        );
        // 这两个 `char::is_alphanumeric()` 认、python 的 `\w` 不认。
        assert_eq!(
            w.count(&chs("\u{345}")),
            0,
            "U+0345（Mn，Other_Alphabetic）"
        );
        assert_eq!(w.count(&chs("\u{208f}")), 0, "U+208F");
        let nw = Regex::compile(r"^\W$", Flags::PLAIN).expect("应当编译");
        assert_eq!(nw.count(&chs("-")), 1);
        assert_eq!(nw.count(&chs("a")), 0);
    }

    #[test]
    fn word_class_inside_brackets_separates_artifact_names_from_invocations() {
        let re = Regex::compile(r"(?<![\w-])assay\b(?![-\w])", Flags::PLAIN).expect("应当编译");
        assert_eq!(re.count(&chs("跑 assay audit")), 1);
        assert_eq!(re.count(&chs("dist/assay-audit-2026-11-18.tar.gz.asc")), 0);
        assert_eq!(re.count(&chs("myassay")), 0);
        // 类里的 `-` 是字面量：`[\w-]` 挡的是连字符，不是「字母数字或连字符」的区间。
        let hy = Regex::compile(r"^[\w-]+$", Flags::PLAIN).expect("应当编译");
        assert_eq!(hy.count(&chs("a-b_c")), 1);
        assert_eq!(hy.count(&chs("a.b")), 0);
    }

    #[test]
    fn word_boundary_is_zero_width_and_reads_the_same_word_set() {
        let re = Regex::compile(r"\bexport\b", Flags::PLAIN).expect("应当编译");
        assert_eq!(re.count(&chs("assay export --out x")), 1);
        assert_eq!(re.count(&chs("assay exportx")), 0);
        assert_eq!(re.count(&chs("assay xexport")), 0);
        // 串首 / 串尾算非词。
        assert_eq!(re.count(&chs("export")), 1);
        let nb = Regex::compile(r"ex\Bport", Flags::PLAIN).expect("应当编译");
        assert_eq!(nb.count(&chs("export")), 1);
        assert_eq!(nb.count(&chs("ex port")), 0);
    }

    #[test]
    fn positive_lookahead_asserts_without_consuming() {
        let re = Regex::compile(r"assay(?=\s|$)", Flags::PLAIN).expect("应当编译");
        assert_eq!(re.count(&chs("assay --help")), 1);
        assert_eq!(re.count(&chs("run assay")), 1);
        assert_eq!(re.count(&chs("assays")), 0);
        let text = chs("run assay now");
        let m = re.find_from(&text, 0).expect("应当命中");
        assert_eq!(re.group_string(&text, &m, 0).as_deref(), Some("assay"));
    }
}
