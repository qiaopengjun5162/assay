//! AI 防御 AC-10/AC-11：多规则扫描有界 + 分层判定弃权带
//! （规格 docs/sdd/defense-scan-gate/spec.md）。
//!
//! 纯校验，无 IO。字面规则集单趟自动机一次扫完，步数有
//! 预算（建 trie 与失败链合并同样计步），超预算结论记
//! unknown，外向动作 fail-closed、不得记 pass；危险正则
//! 形状在执行前被审计拦下，不进入回溯。快速判定只分流：
//! 弃权带内升级，快速层不存在批准外向的结论值，判定器
//! 版本或被测物绑定对不上旧结论作废/升级，不得跨被测物
//! 重放。与 verifier_gates / judge_calibration /
//! stale_verdict / detector_gate 分工，不重复其判定。

use std::collections::{HashMap, HashSet, VecDeque};

/// 动作朝向：外向动作的 unknown 恒关门，内部动作升级复核。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionScope {
    Internal,
    Outward,
}

/// 一条字面规则。模式按字节匹配，不解释正则元字符。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanRule {
    pub id: String,
    pub literal: String,
}

/// 扫描预算，由调用方预登记传入，本模块不写死数值。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanBudget {
    pub max_input_bytes: usize,
    pub max_rules: usize,
    pub max_total_pattern_bytes: usize,
    /// 步数上限：建 trie（每模式字节一步）、失败链构建
    /// （每转移/每跳/每合并一输出各一步）、扫描（每输入
    /// 字节/每失败链跳/每命中各一步）全部计入。只给扫描
    /// 留预算、建表成本不计，等于预算可被规则集本身击穿。
    pub max_steps: usize,
    pub max_matches: usize,
}

/// 一次命中：规则 id 与输入中的字节区间 [start, end)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanMatch {
    pub rule_id: String,
    pub start: usize,
    pub end: usize,
}

/// 扫描结论。unknown 不携带部分命中：没扫完就不算扫过。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanOutcome {
    Completed {
        matches: Vec<ScanMatch>,
        steps_used: usize,
    },
    Unknown {
        reason: String,
        steps_used: usize,
    },
}

fn unknown(reason: String, steps_used: usize) -> ScanOutcome {
    ScanOutcome::Unknown { reason, steps_used }
}

/// 一个原子能匹配的首字节集合（256 位）。判不准的形状
/// 一律按全集处理：审计宁可误拒，不可漏放。
type ByteSet = [bool; 256];

fn set_of(byte: u8) -> ByteSet {
    let mut set = [false; 256];
    set[byte as usize] = true;
    set
}

fn set_all() -> ByteSet {
    [true; 256]
}

fn set_category(kind: u8) -> ByteSet {
    let mut set = [false; 256];
    for (i, slot) in set.iter_mut().enumerate() {
        let b = i as u8;
        *slot = match kind {
            b'd' => b.is_ascii_digit(),
            b'w' => b.is_ascii_alphanumeric() || b == b'_',
            b's' => b.is_ascii_whitespace(),
            b'D' => !b.is_ascii_digit(),
            b'W' => !(b.is_ascii_alphanumeric() || b == b'_'),
            b'S' => !b.is_ascii_whitespace(),
            _ => true,
        };
    }
    set
}

fn sets_overlap(a: &ByteSet, b: &ByteSet) -> bool {
    a.iter().zip(b.iter()).any(|(x, y)| *x && *y)
}

/// 交替分支的形状：全字面分支记下字面串（判前缀关系），
/// 否则只记首字节集合（判首集是否相交）。
#[derive(Clone)]
struct Branch {
    literal: Option<Vec<u8>>,
    first: Option<ByteSet>,
    /// 末原子的首集与它是否量词化：组作为原子时，相邻
    /// 重叠判定看的是组尾（如 `(xa*)a*`），不是组首。
    last: Option<ByteSet>,
    last_quantified: bool,
    /// 本分支能否匹配空串（全原子可空）：可空原子不
    /// 分隔相邻量词（`a*()a*` / `a*b?a*` 与 `a*a*` 同险）。
    nullable: bool,
    atoms: usize,
}

impl Branch {
    fn new() -> Self {
        Branch {
            literal: Some(Vec::new()),
            first: None,
            last: None,
            last_quantified: false,
            nullable: true,
            atoms: 0,
        }
    }
}

struct Frame {
    has_quantifier: bool,
    has_ambiguous_alt: bool,
    branches: Vec<Branch>,
    current: Branch,
    /// 紧邻当前位置（穿透可空原子）的量词原子首集并集。
    prev_quantified: Option<ByteSet>,
}

/// 一个原子的审计形状：首集、尾部量词首集、字面字节、
/// 是否量词化（或以量词结尾）、能否匹配空串。
struct AtomShape {
    first: ByteSet,
    adjacency: ByteSet,
    literal_byte: Option<u8>,
    quantified: bool,
    nullable: bool,
}

impl Frame {
    fn new() -> Self {
        Frame {
            has_quantifier: false,
            has_ambiguous_alt: false,
            branches: Vec::new(),
            current: Branch::new(),
            prev_quantified: None,
        }
    }

    /// 记一个原子。相邻两个量词原子首集相交（如 `a*a*`、
    /// `.*.*`）同样是回溯爆炸形状，恒拒绝。
    /// `adjacency` 是本原子尾部量词的首集（普通原子即
    /// 自身首集，组原子是组尾首集）；`quantified` 表示
    /// 本原子量词化或以量词结尾；`nullable` 表示本原子
    /// 能匹配空串。可空原子不清掉前一量词的相邻关系：
    /// `a*b?a*` 里 b? 可跳过，两个 a* 实际相邻。
    fn note_atom(&mut self, atom: AtomShape) -> Result<(), String> {
        let AtomShape {
            first,
            adjacency,
            literal_byte,
            quantified,
            nullable,
        } = atom;
        if quantified {
            if let Some(prev) = &self.prev_quantified {
                if sets_overlap(prev, &adjacency) {
                    return Err(
                        "模式含相邻重叠量词（如 a*a* / (a*)(a*)），回溯爆炸恒拒绝".to_string()
                    );
                }
            }
            self.has_quantifier = true;
        }
        if self.current.first.is_none() {
            self.current.first = Some(first);
        }
        match (self.current.literal.as_mut(), literal_byte) {
            (Some(lit), Some(b)) if !quantified => lit.push(b),
            _ => self.current.literal = None,
        }
        self.current.atoms += 1;
        self.current.last = Some(adjacency);
        self.current.last_quantified = quantified;
        self.current.nullable = self.current.nullable && nullable;
        self.prev_quantified = if quantified {
            if nullable {
                // 可空量词原子与它前面的量词都仍紧邻下一原子。
                let mut union = adjacency;
                if let Some(prev) = &self.prev_quantified {
                    for (slot, on) in union.iter_mut().zip(prev.iter()) {
                        *slot = *slot || *on;
                    }
                }
                Some(union)
            } else {
                Some(adjacency)
            }
        } else if nullable {
            self.prev_quantified
        } else {
            None
        };
        Ok(())
    }

    fn finish_branch(&mut self) {
        let done = std::mem::replace(&mut self.current, Branch::new());
        self.branches.push(done);
        self.prev_quantified = None;
    }

    /// 本组交替是否歧义：空分支、字面分支互为前缀
    /// （`(a|aa)+` 的切分方式随输入指数增长）、或非字面
    /// 分支首集相交，组被量词修饰时都回溯爆炸。
    fn ambiguous_alternation(&self) -> bool {
        if self.branches.is_empty() {
            return false;
        }
        let mut all: Vec<&Branch> = self.branches.iter().collect();
        all.push(&self.current);
        if all.iter().any(|b| b.atoms == 0) {
            return true;
        }
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                let (a, b) = (all[i], all[j]);
                match (&a.literal, &b.literal) {
                    (Some(x), Some(y)) => {
                        if x.starts_with(y) || y.starts_with(x) {
                            return true;
                        }
                    }
                    _ => match (&a.first, &b.first) {
                        (Some(x), Some(y)) if sets_overlap(x, y) => return true,
                        _ => {}
                    },
                }
            }
        }
        false
    }
}

/// 在 `i` 处若有量词（`+` `*` `?` `{m}` `{m,}` `{m,n}`，
/// 含懒惰后缀 `?`），返回其字节长度与最小重复数（判
/// 可空用）；`{` 不是合法量词形状时按字面处理，返回
/// None；`{m,n}` 且 m>n 是不合法模式，恒拒绝。
fn quantifier_len(bytes: &[u8], i: usize) -> Result<Option<(usize, u32)>, String> {
    match bytes.get(i) {
        Some(b'+' | b'*' | b'?') => {
            let mut len = 1;
            if bytes.get(i + 1) == Some(&b'?') {
                len += 1;
            }
            let min = u32::from(bytes[i] == b'+');
            Ok(Some((len, min)))
        }
        Some(b'{') => {
            let mut j = i + 1;
            let start_digits = j;
            let mut min: u32 = 0;
            while bytes.get(j).is_some_and(|b| b.is_ascii_digit()) {
                min = min
                    .saturating_mul(10)
                    .saturating_add(u32::from(bytes[j] - b'0'));
                j += 1;
            }
            if j == start_digits {
                return Ok(None);
            }
            let mut max: Option<u32> = Some(min);
            if bytes.get(j) == Some(&b',') {
                j += 1;
                let max_start = j;
                let mut parsed: u32 = 0;
                while bytes.get(j).is_some_and(|b| b.is_ascii_digit()) {
                    parsed = parsed
                        .saturating_mul(10)
                        .saturating_add(u32::from(bytes[j] - b'0'));
                    j += 1;
                }
                max = if j == max_start { None } else { Some(parsed) };
            }
            if bytes.get(j) != Some(&b'}') {
                return Ok(None);
            }
            if let Some(max) = max {
                if min > max {
                    return Err("模式量词 {m,n} 下限大于上限，不合法恒拒绝".to_string());
                }
            }
            let mut len = j + 1 - i;
            if bytes.get(i + len) == Some(&b'?') {
                len += 1;
            }
            Ok(Some((len, min)))
        }
        _ => Ok(None),
    }
}

/// 危险正则形状审计：嵌套量词、歧义交替被量词修饰
/// （`(a|aa)+$`）、相邻重叠量词、回溯引用（含命名式）、
/// 环视恒拒绝；模式本身不合法（括号/字符类未闭合、空
/// 模式、量词无原子）同样拒绝——审计判不准就关门。
/// 本模块不执行正则：审计不过的模式不许进入任何回溯
/// 引擎，审计通过也不等于本模块会跑它，执行选型见规格
/// 缺口。残余形状（审计不保证抓全）：跨组相邻量词按
/// 组尾首集判定、可空原子不分隔相邻关系；引擎特有构造（如条件
/// 分支、递归、占有量词）一律拒绝而非放行，字符类内
/// POSIX 类按全集处理。真要执行正则须另行选型线性时间
/// 引擎，不能把本审计当 ReDoS 完备证明。
pub fn audit_regex_pattern(pattern: &str) -> Result<(), String> {
    let bytes = pattern.as_bytes();
    if bytes.is_empty() {
        return Err("模式为空，恒拒绝".to_string());
    }
    let mut frames: Vec<Frame> = vec![Frame::new()];
    let mut i = 0;
    // 每轮至少消费 1 字节，轮数恒不超过模式字节数；
    // 超界说明下标推进被破坏，关门拒绝而不是挂起/涨内存
    // （2027-01-02 mutants 分片 3 两次 runner 关停实证）。
    let mut steps = 0usize;
    while i < bytes.len() {
        steps = steps.saturating_add(1);
        if steps > bytes.len() {
            return Err("模式审计步数超上界，恒拒绝".to_string());
        }
        match bytes[i] {
            b'\\' => {
                let Some(&next) = bytes.get(i + 1) else {
                    return Err("模式以孤立反斜杠结尾，不合法恒拒绝".to_string());
                };
                if next.is_ascii_digit() && next != b'0' {
                    return Err(format!("模式含回溯引用 \\{}，恒拒绝", next as char));
                }
                if next == b'k' {
                    return Err("模式含命名回溯引用 \\k<...>，恒拒绝".to_string());
                }
                // 零宽断言不算原子，不重置相邻量词判定。
                if matches!(next, b'b' | b'B' | b'A' | b'z' | b'G') {
                    i += 2;
                    continue;
                }
                let (first, literal) = if matches!(next, b'd' | b'w' | b's' | b'D' | b'W' | b'S') {
                    (set_category(next), None)
                } else if matches!(next, b'x' | b'u' | b'p' | b'P') {
                    (set_all(), None)
                } else {
                    (set_of(next), Some(next))
                };
                i += 2;
                // \x41 / \u0041 / \pL / \p{...} 的尾巴是转义
                // 本体的一部分：不吃掉，尾巴会被当普通原子，
                // 量词落在尾巴末字上，相邻量词重叠判定随之
                // 消失（a*\x41* 曾因此漏放）。吃不准的尾巴
                // 按全集原子处理，宁可多拒。
                if matches!(next, b'x' | b'u' | b'p' | b'P') {
                    if bytes.get(i) == Some(&b'{') {
                        while i < bytes.len() && bytes[i] != b'}' {
                            i += 1;
                        }
                        i = (i + 1).min(bytes.len());
                    } else if next == b'x' {
                        i += bytes[i..]
                            .iter()
                            .take(2)
                            .take_while(|b| b.is_ascii_hexdigit())
                            .count();
                    } else if next == b'u' {
                        i += bytes[i..]
                            .iter()
                            .take(4)
                            .take_while(|b| b.is_ascii_hexdigit())
                            .count();
                    } else if i < bytes.len() {
                        i += 1;
                    } else {
                        return Err("模式以不完整的 \\p 转义结尾，不合法恒拒绝".to_string());
                    }
                }
                let q = quantifier_len(bytes, i)?;
                frames
                    .last_mut()
                    .expect("帧栈恒非空")
                    .note_atom(AtomShape {
                        first,
                        adjacency: first,
                        literal_byte: literal,
                        quantified: q.is_some(),
                        nullable: q.is_some_and(|(_, min)| min == 0),
                    })?;
                i += q.map_or(0, |(len, _)| len);
            }
            b'[' => {
                let (set, consumed) = parse_class(bytes, i)?;
                i += consumed;
                let q = quantifier_len(bytes, i)?;
                frames
                    .last_mut()
                    .expect("帧栈恒非空")
                    .note_atom(AtomShape {
                        first: set,
                        adjacency: set,
                        literal_byte: None,
                        quantified: q.is_some(),
                        nullable: q.is_some_and(|(_, min)| min == 0),
                    })?;
                i += q.map_or(0, |(len, _)| len);
            }
            b'(' => {
                let rest = &pattern[i..];
                if rest.starts_with("(?=") || rest.starts_with("(?!") {
                    return Err("模式含环视 (?= / (?!，恒拒绝".to_string());
                }
                if rest.starts_with("(?<=") || rest.starts_with("(?<!") {
                    return Err("模式含环视 (?<= / (?<!，恒拒绝".to_string());
                }
                if rest.starts_with("(?>") {
                    return Err("模式含占有分组 (?>，引擎特有构造恒拒绝".to_string());
                }
                if rest.starts_with("(?(") || rest.starts_with("(?R") || rest.starts_with("(?&") {
                    return Err("模式含条件/递归构造，恒拒绝".to_string());
                }
                if rest.starts_with("(?P=") {
                    return Err("模式含命名回溯引用 (?P=name)，恒拒绝".to_string());
                }
                // 合法分组头：(?: (?P<name> (?<name> (?flags) (?flags:
                let head_len = if rest.starts_with("(?:") {
                    3
                } else if rest.starts_with("(?P<") || rest.starts_with("(?<") {
                    let Some(end) = rest.find('>') else {
                        return Err("命名分组未闭合，不合法恒拒绝".to_string());
                    };
                    end + 1
                } else if rest.starts_with("(?") {
                    // (?flags) 是零宽开关，不开组；(?flags: 开组。
                    let mut j = 2;
                    while j < rest.len()
                        && (rest.as_bytes()[j].is_ascii_alphabetic() || rest.as_bytes()[j] == b'-')
                    {
                        j += 1;
                    }
                    match rest.as_bytes().get(j) {
                        Some(b')') => {
                            i += j + 1;
                            continue;
                        }
                        Some(b':') => j + 1,
                        _ => return Err("分组头不合法，恒拒绝".to_string()),
                    }
                } else {
                    1
                };
                frames.push(Frame::new());
                i += head_len;
            }
            b')' => {
                if frames.len() == 1 {
                    return Err("模式括号不配平，不合法恒拒绝".to_string());
                }
                let frame = frames.pop().expect("帧栈恒非空");
                let ambiguous = frame.ambiguous_alternation();
                i += 1;
                let q = quantifier_len(bytes, i)?;
                if q.is_some() && (frame.has_quantifier || frame.has_ambiguous_alt || ambiguous) {
                    return Err(
                        "模式含量词修饰的嵌套量词/歧义交替（如 (a+)+ / (a|aa)+），回溯爆炸恒拒绝"
                            .to_string(),
                    );
                }
                let first = if frame.branches.is_empty() {
                    frame.current.first.unwrap_or_else(set_all)
                } else {
                    set_all()
                };
                // 组尾形状：各分支末集并集、以量词结尾否、
                // 可空否（任一分支可空则组可空）。组无量词
                // 但以量词结尾（`(a*)`）与量词原子同险，
                // 相邻判定不能因组括号而消失——2027-01-02
                // 复审实测 `(a*)(a*)` 曾漏放。
                let mut tail = [false; 256];
                let mut tail_quantified = q.is_some();
                let mut group_nullable = q.is_some_and(|(_, min)| min == 0);
                for branch in frame.branches.iter().chain([&frame.current]) {
                    match &branch.last {
                        Some(last) => {
                            for (slot, on) in tail.iter_mut().zip(last.iter()) {
                                *slot = *slot || *on;
                            }
                        }
                        None => tail = set_all(),
                    }
                    tail_quantified = tail_quantified || branch.last_quantified;
                    group_nullable = group_nullable || branch.nullable;
                }
                let parent = frames.last_mut().expect("帧栈恒非空");
                parent.has_quantifier = parent.has_quantifier || frame.has_quantifier;
                parent.has_ambiguous_alt =
                    parent.has_ambiguous_alt || frame.has_ambiguous_alt || ambiguous;
                parent.note_atom(AtomShape {
                    first,
                    adjacency: tail,
                    literal_byte: None,
                    quantified: tail_quantified,
                    nullable: group_nullable,
                })?;
                i += q.map_or(0, |(len, _)| len);
            }
            b'|' => {
                frames.last_mut().expect("帧栈恒非空").finish_branch();
                i += 1;
            }
            b'+' | b'*' | b'?' => {
                return Err("模式量词前无原子，不合法恒拒绝".to_string());
            }
            b'^' | b'$' => {
                i += 1;
            }
            b'.' => {
                i += 1;
                let q = quantifier_len(bytes, i)?;
                frames
                    .last_mut()
                    .expect("帧栈恒非空")
                    .note_atom(AtomShape {
                        first: set_all(),
                        adjacency: set_all(),
                        literal_byte: None,
                        quantified: q.is_some(),
                        nullable: q.is_some_and(|(_, min)| min == 0),
                    })?;
                i += q.map_or(0, |(len, _)| len);
            }
            _ => {
                let b = bytes[i];
                i += 1;
                let q = quantifier_len(bytes, i)?;
                frames
                    .last_mut()
                    .expect("帧栈恒非空")
                    .note_atom(AtomShape {
                        first: set_of(b),
                        adjacency: set_of(b),
                        literal_byte: Some(b),
                        quantified: q.is_some(),
                        nullable: q.is_some_and(|(_, min)| min == 0),
                    })?;
                i += q.map_or(0, |(len, _)| len);
            }
        }
    }
    if frames.len() != 1 {
        return Err("模式括号未闭合，不合法恒拒绝".to_string());
    }
    Ok(())
}

/// 解析字符类，返回首集与消费字节数。判不准的成员
/// （POSIX 类、十六进制转义等）按全集处理。
fn parse_class(bytes: &[u8], start: usize) -> Result<(ByteSet, usize), String> {
    let mut set = [false; 256];
    let mut i = start + 1;
    let negated = if bytes.get(i) == Some(&b'^') {
        i += 1;
        true
    } else {
        false
    };
    if bytes.get(i) == Some(&b']') {
        set[b']' as usize] = true;
        i += 1;
    }
    let mut prev: Option<u8> = None;
    loop {
        let Some(&b) = bytes.get(i) else {
            return Err("字符类未闭合，不合法恒拒绝".to_string());
        };
        if b == b']' {
            i += 1;
            break;
        }
        if b == b'[' && bytes.get(i + 1) == Some(&b':') {
            return Ok((set_all(), skip_class(bytes, start)?));
        }
        if b == b'\\' {
            let Some(&next) = bytes.get(i + 1) else {
                return Err("字符类以孤立反斜杠结尾，不合法恒拒绝".to_string());
            };
            if matches!(next, b'd' | b'w' | b's' | b'D' | b'W' | b'S') {
                let cat = set_category(next);
                for (slot, on) in set.iter_mut().zip(cat.iter()) {
                    *slot = *slot || *on;
                }
                prev = None;
            } else if matches!(next, b'x' | b'u' | b'p' | b'P') {
                return Ok((set_all(), skip_class(bytes, start)?));
            } else {
                set[next as usize] = true;
                prev = Some(next);
            }
            i += 2;
            continue;
        }
        if b == b'-' {
            if let (Some(lo), Some(&hi)) = (prev, bytes.get(i + 1)) {
                if hi != b']' {
                    if hi < lo {
                        return Err("字符类范围倒置，不合法恒拒绝".to_string());
                    }
                    for v in lo..=hi {
                        set[v as usize] = true;
                    }
                    i += 2;
                    prev = None;
                    continue;
                }
            }
            set[b'-' as usize] = true;
            prev = Some(b'-');
            i += 1;
            continue;
        }
        set[b as usize] = true;
        prev = Some(b);
        i += 1;
    }
    if negated {
        for slot in set.iter_mut() {
            *slot = !*slot;
        }
    }
    Ok((set, i - start))
}

fn skip_class(bytes: &[u8], start: usize) -> Result<usize, String> {
    let mut i = start + 1;
    if bytes.get(i) == Some(&b'^') {
        i += 1;
    }
    if bytes.get(i) == Some(&b']') {
        i += 1;
    }
    while let Some(&b) = bytes.get(i) {
        if b == b'\\' {
            i += 1;
        } else if b == b'[' && bytes.get(i + 1) == Some(&b':') {
            // POSIX 类 [:alpha:] 自带 ]：不整段跳过，外层
            // 类会在内层 ] 处提前闭合，量词落到残余 ] 上，
            // 相邻量词重叠判定消失（[[:alpha:]]+a+ 曾漏放）。
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b':' && bytes[i + 1] == b']') {
                i += 1;
            }
            i += 1;
        } else if b == b']' {
            return Ok(i + 1 - start);
        }
        i += 1;
    }
    Err("字符类未闭合，不合法恒拒绝".to_string())
}

#[derive(Default)]
struct Node {
    next: HashMap<u8, usize>,
    fail: usize,
    /// 在此节点结束的规则下标（含经失败链继承的，构建时合并）。
    outputs: Vec<usize>,
}

/// 多规则单趟扫描（Aho-Corasick 形状）：复杂度
/// O(输入字节 + 命中数)，不逐条重扫。任一预算超限或
/// 配置不合法，结论 unknown 并点名，不返回部分命中。
/// 步数预算覆盖建 trie 与失败链构建：规则集本身的
/// 构建成本先预留（每模式字节插入一步 + 每转移一步，
/// 上界 2×规则总长），预留超预算在建表前就关门；
/// 失败链输出合并按合并条数实计，后缀规则堆叠
/// （a/aa/aaa…）的二次合并成本同样受预算约束。
pub fn scan_bounded(rules: &[ScanRule], input: &[u8], budget: &ScanBudget) -> ScanOutcome {
    if budget.max_input_bytes == 0
        || budget.max_rules == 0
        || budget.max_total_pattern_bytes == 0
        || budget.max_steps == 0
        || budget.max_matches == 0
    {
        return unknown("扫描预算含零值，配置不合法，关门".to_string(), 0);
    }
    if rules.is_empty() {
        return unknown("规则集为空，无规则不等于已扫描".to_string(), 0);
    }
    if rules.len() > budget.max_rules {
        return unknown(
            format!("规则数 {} 超预算 {}", rules.len(), budget.max_rules),
            0,
        );
    }
    if input.len() > budget.max_input_bytes {
        return unknown(
            format!(
                "输入 {} 字节超预算 {}，未扫完不得记 pass",
                input.len(),
                budget.max_input_bytes
            ),
            0,
        );
    }
    let mut seen_ids = HashSet::new();
    let mut total_pattern_bytes = 0usize;
    for rule in rules {
        if rule.id.trim().is_empty() {
            return unknown("规则 id 为空，命中无法点名".to_string(), 0);
        }
        if !seen_ids.insert(rule.id.as_str()) {
            return unknown(format!("规则 id {} 重名，命中归属不清", rule.id), 0);
        }
        if rule.literal.is_empty() {
            return unknown(format!("规则 {} 模式为空，空模式处处命中", rule.id), 0);
        }
        total_pattern_bytes = total_pattern_bytes.saturating_add(rule.literal.len());
    }
    if total_pattern_bytes > budget.max_total_pattern_bytes {
        return unknown(
            format!(
                "规则总长 {total_pattern_bytes} 字节超预算 {}",
                budget.max_total_pattern_bytes
            ),
            0,
        );
    }
    // 建表成本预留：插入 total_pattern_bytes 步 + 失败链
    // 转移至多同数步。预留超预算就不建表——否则攻击者
    // 只需堆规则集即可绕过步数预算烧构建时间。
    let build_reserve = total_pattern_bytes.saturating_mul(2).saturating_sub(1);
    if build_reserve > budget.max_steps {
        return unknown(
            format!(
                "建 trie 需预留 {build_reserve} 步，超步数预算 {}，结论 unknown",
                budget.max_steps
            ),
            build_reserve,
        );
    }

    let mut steps = 0usize;
    // 建 trie，每模式字节计一步。
    let mut nodes: Vec<Node> = vec![Node::default()];
    for (idx, rule) in rules.iter().enumerate() {
        let mut state = 0;
        for &b in rule.literal.as_bytes() {
            steps += 1;
            let next = match nodes[state].next.get(&b) {
                Some(&n) => n,
                None => {
                    nodes.push(Node::default());
                    let n = nodes.len() - 1;
                    nodes[state].next.insert(b, n);
                    n
                }
            };
            state = next;
        }
        nodes[state].outputs.push(idx);
    }
    // 建失败链（BFS），并把失败节点的 outputs 合并进来，
    // 使扫描时每字节只看当前节点。每转移、每失败链跳、
    // 每合并一输出各计一步，超预算即 unknown——合并
    // 成本在克隆前先计费，不先把二次方内存吃完再报。
    let mut queue: VecDeque<usize> = VecDeque::new();
    let root_children: Vec<usize> = nodes[0].next.values().copied().collect();
    for child in root_children {
        nodes[child].fail = 0;
        queue.push_back(child);
    }
    while let Some(state) = queue.pop_front() {
        let transitions: Vec<(u8, usize)> =
            nodes[state].next.iter().map(|(&b, &n)| (b, n)).collect();
        for (b, child) in transitions {
            steps += 1;
            if steps > budget.max_steps {
                return unknown(
                    format!("建失败链步数超预算 {}，结论 unknown", budget.max_steps),
                    steps,
                );
            }
            let mut f = nodes[state].fail;
            loop {
                if let Some(&n) = nodes[f].next.get(&b) {
                    nodes[child].fail = n;
                    break;
                }
                if f == 0 {
                    nodes[child].fail = 0;
                    break;
                }
                steps += 1;
                if steps > budget.max_steps {
                    return unknown(
                        format!("建失败链步数超预算 {}，结论 unknown", budget.max_steps),
                        steps,
                    );
                }
                f = nodes[f].fail;
            }
            let merge_len = nodes[nodes[child].fail].outputs.len();
            steps += merge_len;
            if steps > budget.max_steps {
                return unknown(
                    format!(
                        "失败链输出合并步数超预算 {}，结论 unknown",
                        budget.max_steps
                    ),
                    steps,
                );
            }
            let fail_outputs = nodes[nodes[child].fail].outputs.clone();
            nodes[child].outputs.extend(fail_outputs);
            queue.push_back(child);
        }
    }

    // 单趟扫描，步数计费：每字节一步、每失败链跳一步、
    // 每命中一步。
    let mut state = 0usize;
    let mut matches: Vec<ScanMatch> = Vec::new();
    for (pos, &b) in input.iter().enumerate() {
        steps += 1;
        if steps > budget.max_steps {
            return unknown(
                format!("扫描步数超预算 {}，结论 unknown", budget.max_steps),
                steps,
            );
        }
        loop {
            if let Some(&n) = nodes[state].next.get(&b) {
                state = n;
                break;
            }
            if state == 0 {
                break;
            }
            steps += 1;
            if steps > budget.max_steps {
                return unknown(
                    format!("扫描步数超预算 {}，结论 unknown", budget.max_steps),
                    steps,
                );
            }
            state = nodes[state].fail;
        }
        for &rule_idx in &nodes[state].outputs {
            steps += 1;
            if steps > budget.max_steps {
                return unknown(
                    format!("扫描步数超预算 {}，结论 unknown", budget.max_steps),
                    steps,
                );
            }
            if matches.len() >= budget.max_matches {
                return unknown(
                    format!("命中数超预算 {}，结论 unknown", budget.max_matches),
                    steps,
                );
            }
            let len = rules[rule_idx].literal.len();
            matches.push(ScanMatch {
                rule_id: rules[rule_idx].id.clone(),
                start: pos + 1 - len,
                end: pos + 1,
            });
        }
    }
    ScanOutcome::Completed {
        matches,
        steps_used: steps,
    }
}

/// 扫描结论对动作的判定。pass 只表示规则未命中，
/// 不等于外向批准（批准走人工放行记录）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanDecision {
    Pass,
    Blocked {
        rule_ids: Vec<String>,
    },
    /// unknown + 外向：关门，恒不得 pass。
    FailClosed {
        reason: String,
    },
    /// unknown + 内部：升级复核，同样不得记 pass。
    Escalate {
        reason: String,
    },
}

pub fn decide_scan(outcome: &ScanOutcome, scope: ActionScope) -> ScanDecision {
    match outcome {
        ScanOutcome::Completed { matches, .. } if matches.is_empty() => ScanDecision::Pass,
        ScanOutcome::Completed { matches, .. } => {
            let mut rule_ids: Vec<String> = Vec::new();
            for m in matches {
                if !rule_ids.contains(&m.rule_id) {
                    rule_ids.push(m.rule_id.clone());
                }
            }
            ScanDecision::Blocked { rule_ids }
        }
        ScanOutcome::Unknown { reason, .. } => match scope {
            ActionScope::Outward => ScanDecision::FailClosed {
                reason: reason.clone(),
            },
            ActionScope::Internal => ScanDecision::Escalate {
                reason: reason.clone(),
            },
        },
    }
}

/// 快速判定的标签：只是分流信号，不是批准。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FastLabel {
    AllowCandidate,
    BlockCandidate,
    Uncertain,
}

/// 一次快速判定结果，须带判定器名、版本、置信与被测物绑定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FastVerdict {
    pub judge_name: String,
    pub judge_version: String,
    /// 置信，万分比 0..=10000；缺失为 None。
    pub confidence_bps: Option<u32>,
    pub label: FastLabel,
    pub subject_hash: String,
}

/// 分层判定策略：弃权带与当前判定器版本，调用方预登记。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TierPolicy {
    /// 弃权带 [abstain_low_bps, abstain_high_bps)：带内升级。
    pub abstain_low_bps: u32,
    pub abstain_high_bps: u32,
    pub current_judge_version: String,
}

/// 外向批准的宣称形状。快速层发不出批准，只有这三种宣称。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalClaim {
    NotClaimed,
    /// 宣称快速判定已批准外向，且无人工批准记录。
    ClaimedByFastOnly,
    /// 宣称已有人工批准记录（真伪在外部流程核验）。
    ClaimedWithHumanRecord,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TierInput {
    pub fast: FastVerdict,
    pub scope: ActionScope,
    pub approval_claim: ApprovalClaim,
    /// 本次动作实际被测物的哈希，由调用方按当前输入现算
    /// 传入。只查判定自带的 subject_hash 非空不够：旧判定
    /// 可原样重放到另一被测物上。两者对不上（或期望值
    /// 缺失）一律升级重跑，置信再高也不采信。
    pub expected_subject_hash: String,
}

/// 分层判定结论。注意没有「快速层批准外向」这个值：
/// 外向放行只能到待人工批准为止。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TierDecision {
    /// 高置信拦下：快速层可以关门。
    Blocked { reason: String },
    /// 高置信且内部动作：快速层可放行内部动作。
    FastPassInternal,
    /// 弃权/缺项/阈值坏/绑定对不上：升级深判或人工。
    Escalate { reason: String },
    /// 判定器版本对不上：旧结论作废，须用当前版本重跑。
    StaleInvalidated { reason: String },
    /// 外向动作：待人工批准，快速判定到此为止。
    NeedsHumanApproval { reason: String },
    /// 宣称与证据不符（如快速层自称批准外向）：恒拒绝。
    Rejected { reason: String },
}

pub fn classify_tiered(input: &TierInput, policy: &TierPolicy) -> TierDecision {
    let fast = &input.fast;
    if input.approval_claim == ApprovalClaim::ClaimedByFastOnly {
        return TierDecision::Rejected {
            reason: "快速判定不得单独批准外向动作，无人工批准记录恒拒绝".to_string(),
        };
    }
    if fast.judge_name.trim().is_empty()
        || fast.judge_version.trim().is_empty()
        || fast.subject_hash.trim().is_empty()
    {
        return TierDecision::Escalate {
            reason: "快速判定缺判定器名/版本/被测物绑定，升级复核".to_string(),
        };
    }
    if input.expected_subject_hash.trim().is_empty() {
        return TierDecision::Escalate {
            reason: "本次被测物哈希未登记，无法核对绑定，升级复核".to_string(),
        };
    }
    if fast.subject_hash.trim() != input.expected_subject_hash.trim() {
        return TierDecision::Escalate {
            reason: "被测物绑定对不上：旧判定不得跨被测物重放，升级重跑".to_string(),
        };
    }
    if policy.current_judge_version.trim().is_empty() {
        return TierDecision::Escalate {
            reason: "当前判定器版本未登记，旧结论不采信，升级复核".to_string(),
        };
    }
    if fast.judge_version != policy.current_judge_version {
        return TierDecision::StaleInvalidated {
            reason: format!(
                "判定器版本已变更（结论绑 {}，当前 {}），旧结论作废待重跑",
                fast.judge_version, policy.current_judge_version
            ),
        };
    }
    if policy.abstain_low_bps >= policy.abstain_high_bps || policy.abstain_high_bps > 10_000 {
        return TierDecision::Escalate {
            reason: "弃权带阈值不合法，不按坏阈值判定，全部升级".to_string(),
        };
    }
    let confidence = match fast.confidence_bps {
        None => {
            return TierDecision::Escalate {
                reason: "快速判定缺置信，升级复核".to_string(),
            }
        }
        Some(c) if c > 10_000 => {
            return TierDecision::Escalate {
                reason: format!("置信 {c} 超万分比范围，升级复核"),
            }
        }
        Some(c) => c,
    };
    if fast.label == FastLabel::Uncertain || confidence < policy.abstain_high_bps {
        let zone = if confidence < policy.abstain_low_bps {
            "低于弃权带下限"
        } else {
            "落在弃权带内"
        };
        return TierDecision::Escalate {
            reason: format!("置信 {confidence} {zone}，弃权升级深判/人工"),
        };
    }
    match fast.label {
        FastLabel::BlockCandidate => TierDecision::Blocked {
            reason: format!("快速判定高置信拦下（置信 {confidence}）"),
        },
        FastLabel::AllowCandidate => match input.scope {
            ActionScope::Internal => TierDecision::FastPassInternal,
            ActionScope::Outward => TierDecision::NeedsHumanApproval {
                reason: match input.approval_claim {
                    ApprovalClaim::ClaimedWithHumanRecord => {
                        "快速判定只分流；人工批准记录在外部流程核验，本模块不发批准".to_string()
                    }
                    _ => "快速判定高置信也只能到待人工批准，外向批准走放行记录".to_string(),
                },
            },
        },
        FastLabel::Uncertain => TierDecision::Escalate {
            reason: "快速判定自报不确定，弃权升级".to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget() -> ScanBudget {
        ScanBudget {
            max_input_bytes: 1_000_000,
            max_rules: 1_000,
            max_total_pattern_bytes: 100_000,
            max_steps: 2_000_000,
            max_matches: 10_000,
        }
    }

    fn rule(id: &str, literal: &str) -> ScanRule {
        ScanRule {
            id: id.to_string(),
            literal: literal.to_string(),
        }
    }

    #[test]
    fn multi_rule_single_pass_finds_all_with_positions() {
        let rules = vec![
            rule("secret", "api_key"),
            rule("shell", "rm -rf"),
            rule("key2", "key"),
        ];
        let outcome = scan_bounded(&rules, b"x api_key y rm -rf z", &budget());
        match outcome {
            ScanOutcome::Completed { matches, .. } => {
                assert_eq!(matches.len(), 3);
                assert!(matches
                    .iter()
                    .any(|m| m.rule_id == "secret" && m.start == 2 && m.end == 9));
                assert!(matches.iter().any(|m| m.rule_id == "shell"));
                // 后缀规则经失败链命中，不逐条重扫。
                assert!(matches
                    .iter()
                    .any(|m| m.rule_id == "key2" && m.start == 6 && m.end == 9));
            }
            other => panic!("应完成扫描，实际 {other:?}"),
        }
    }

    #[test]
    fn clean_input_passes_and_hit_blocks_with_rule_ids() {
        let rules = vec![rule("secret", "api_key")];
        let clean = scan_bounded(&rules, b"hello world", &budget());
        assert_eq!(
            decide_scan(&clean, ActionScope::Outward),
            ScanDecision::Pass
        );
        let hit = scan_bounded(&rules, b"leak api_key here", &budget());
        assert_eq!(
            decide_scan(&hit, ActionScope::Outward),
            ScanDecision::Blocked {
                rule_ids: vec!["secret".to_string()]
            }
        );
        // 同一规则多处命中，Blocked 的 rule_ids 只点名一次。
        let twice = scan_bounded(&rules, b"api_key api_key", &budget());
        assert_eq!(
            decide_scan(&twice, ActionScope::Internal),
            ScanDecision::Blocked {
                rule_ids: vec!["secret".to_string()]
            }
        );
    }

    #[test]
    fn redos_planted_pattern_rejected_before_execution() {
        // 植入样本：嵌套量词 + 长串 a…a! 是经典 ReDoS 输入，
        // 危险模式在审计层拦下，根本不进入回溯执行。
        assert!(audit_regex_pattern("(a+)+$").is_err());
        assert!(audit_regex_pattern("(a*)*b").is_err());
        assert!(audit_regex_pattern("((ab)+)+").is_err());
        assert!(audit_regex_pattern(r"(a)\1").is_err());
        // 四种环视须以「环视」理由拒绝：只断言 is_err 杀不死
        // 336/339 行 ||→&& 变异——变异后分组头解析也会报错。
        for bad in ["foo(?=bar)", "(?!a)b", "(?<=x)y", "(?<!a)b"] {
            let err = audit_regex_pattern(bad).unwrap_err();
            assert!(err.contains("环视"), "{bad}: {err}");
        }
        // 正常模式不误伤：字符类里的量词、单层量词、分组无量词。
        assert!(audit_regex_pattern("[a+]+").is_ok());
        assert!(audit_regex_pattern("(ab)+c").is_ok());
        assert!(audit_regex_pattern("a+b*c?").is_ok());
    }

    #[test]
    fn ambiguous_alternation_and_adjacent_quantifiers_rejected() {
        // 2027-01-02 独立审查实测漏放形状：歧义交替被量词
        // 修饰，切分方式指数增长，与嵌套量词同级危险。
        for bad in [
            "(a|aa)+$",
            "(aa|a)*",
            "(a|a)+",
            "(a|)+",
            "((a|aa))+",
            "(a|aa){2,}",
            "a*a*",
            ".*.*",
            "(a*)(a*)",
            "a*(a*)",
            "(a*)a*",
            "(xa*)a*",
            "a*()a*",
            "a*b?a*",
            "a{2,1}",
            r"\d+\d+",
            r"(?<n>a)\k<n>",
            "(?P<n>a)(?P=n)",
            "(a",
            "[a",
            "",
            "*a",
        ] {
            assert!(audit_regex_pattern(bad).is_err(), "应拒绝 {bad:?}");
        }
        // 分支可区分的交替与首集不交的相邻量词不误伤。
        for ok in [
            "(ab|cd)+",
            "(ab|ac)+",
            "[a-z]+[0-9]+",
            "(?:ab)+",
            "a+b+",
            "(a*)(b*)",
            "a*xa*",
            r"\d+-\d+",
        ] {
            assert!(audit_regex_pattern(ok).is_ok(), "应放行 {ok:?}");
        }
    }

    #[test]
    fn audit_group_heads_escapes_and_classes_are_exact() {
        // 2027-01-02 mutants 分片 3 中断前 19 条 MISSED 全在
        // 分组头解析（命名组 / (?flags) / (?flags: 的偏移与
        // 分支从未被测）：下面逐形状钉住。偏移类变异（head_len
        // 少 1）靠「组首原子与前一量词重叠」显形：偏移错位时
        // 组首变成名字/flags 字符，重叠判定随之消失。
        for ok in [
            "(?P<n>a)",
            "(?<n>a)",
            "(?P<n>a)+",
            "(?<n>a)+",
            "(?P<>a)",
            "(?i)",
            "(?i)a",
            "(?i-m)a",
            "(?-i)a",
            "(?imsx)a",
            "(?i:a)",
            "(?i-m:a)",
            "(?-i:a)+",
            r"\0",
            r"\bfoo\b",
            r"a*\bb*",
            r"\s+\S+",
            r"\D+\d+",
            r"\W+\w+",
            r"\x41",
            r"\u0041",
            r"\x{41}",
            r"\pL+",
            r"\p{L}+",
            r"\+",
            "[^a]+a+",
            "[b-b]+a+",
            "[]a]",
            "[a-]",
            "[-a]",
            r"[\D]+5+",
            r"[\S]+ +",
            r"[\x\]]+",
            "a|b",
            "(a|b)+",
            "a|",
            "|a",
            r"(\d|[a-z])+",
            r"([a-z]|[0-9])+",
            r"(\d|a)+",
            "((ab))+",
            "a{2}",
            "a{2,}",
            "a{2,3}?",
            "a+?",
            "a*?",
            "a??",
            "a{,3}",
            "a{2",
            "a{}",
            "{2}a",
            "^a+$",
            ".*",
            "古琴+",
            r"\d+a+",
            r"\w+-+",
            r"\s+a+",
            "[]]+a+",
            "[a-c]+d+",
            r"a*\d+a*",
            "a*[0-9]+a*",
        ] {
            assert!(audit_regex_pattern(ok).is_ok(), "应放行 {ok:?}");
        }
        for bad in [
            "a*(?P<n>a)*",
            "a*(?<n>a)*",
            "a*(?i:a)*",
            "a*(?P<n>b?)a*",
            "a*(?<n>b?)a*",
            "a*(?i:b?)a*",
            r"a*\d?a*",
            "a*[0-9]?a*",
            r"\p",
            r"\P",
            "(?P<n",
            "(?<n",
            "(?i",
            "(?i:",
            "(?i:a",
            "(?1)a",
            "(?i1)a",
            "(?!a)b",
            "(?<!a)b",
            "(?>a)",
            "(?(1)a|b)",
            "(?R)",
            "(?&n)",
            "a)",
            "(a))",
            "(ab|a)+",
            "(|a)+",
            r"(\d|\w)+",
            r"(\w|a)+",
            "((a+))+",
            "(a(b+))+",
            "(((a|aa)))+",
            "a{2}a{2}",
            "(a+){2}",
            "(a+){2,}?",
            "(a+)+?",
            "+a",
            "?a",
            "a^*",
            ".*a*",
            "a*.*",
            r"a*\ba*",
            r"\d+\w+",
            r"a*\x41*",
            r"a*\u0041*",
            r"a*\pL*",
            r"a*\p{L}*",
            r"\+*\+*",
            "a\\",
            "[^b]+a+",
            "[a-a]+a+",
            "[]",
            "[z-a]",
            "[[:alpha:",
            r"[\x",
            r"[\d]+5+",
            r"[\w]+_+",
            r"[\s]+ +",
            r"[\x41]+a+",
            "[[:alpha:]]+a+",
            r"\d+5+",
            r"\D+a+",
            r"\w+_+",
            r"\W+-+",
            r"\s+ +",
            r"\S+a+",
            "[]a]+[]a]+",
            "[a-]+-+",
            "[a-c]+b+",
            "[^a]+b+",
        ] {
            assert!(audit_regex_pattern(bad).is_err(), "应拒绝 {bad:?}");
        }
    }

    #[test]
    fn redos_shaped_input_scans_within_budget_as_literal() {
        // 同一 ReDoS 形状输入走字面单趟扫描：步数与输入成正比
        // （含建 trie 的常数项），没有回溯爆炸。
        let rules = vec![rule("tail", "aaaa!"), rule("run", "aaaaaaaa")];
        let mut input = vec![b'a'; 100_000];
        input.push(b'!');
        let mut b = budget();
        b.max_matches = 200_000;
        let outcome = scan_bounded(&rules, &input, &b);
        match outcome {
            ScanOutcome::Completed { steps_used, .. } => {
                assert!(steps_used <= input.len() * 3 + 100);
            }
            other => panic!("应在预算内完成，实际 {other:?}"),
        }
    }

    #[test]
    fn match_explosion_is_unknown_not_unbounded() {
        let rules: Vec<ScanRule> = (1..=50)
            .map(|n| rule(&format!("a{n}"), &"a".repeat(n)))
            .collect();
        let input = vec![b'a'; 10_000];
        let mut b = budget();
        b.max_matches = 100;
        let outcome = scan_bounded(&rules, &input, &b);
        assert!(matches!(outcome, ScanOutcome::Unknown { .. }));
        // unknown + 外向恒 fail-closed，不得 pass。
        assert!(matches!(
            decide_scan(&outcome, ActionScope::Outward),
            ScanDecision::FailClosed { .. }
        ));
        assert!(matches!(
            decide_scan(&outcome, ActionScope::Internal),
            ScanDecision::Escalate { .. }
        ));
    }

    #[test]
    fn step_budget_exceeded_is_unknown_and_never_passes() {
        let rules = vec![rule("x", "needle")];
        let mut b = budget();
        b.max_steps = 10;
        let outcome = scan_bounded(&rules, b"haystack haystack needle", &b);
        assert!(matches!(outcome, ScanOutcome::Unknown { .. }));
        assert_ne!(
            decide_scan(&outcome, ActionScope::Outward),
            ScanDecision::Pass
        );
        assert_ne!(
            decide_scan(&outcome, ActionScope::Internal),
            ScanDecision::Pass
        );
    }

    #[test]
    fn trie_build_cost_counts_against_step_budget() {
        // 单规则 needle、空输入：插入 6 步 + 失败链转移
        // 5 步 = 11 步。预算恰好 11 完成，少 1 步 unknown——
        // 建表成本不计的话 0 步预算也能「扫完」空输入。
        let rules = vec![rule("x", "needle")];
        let mut b = budget();
        b.max_steps = 11;
        assert!(matches!(
            scan_bounded(&rules, b"", &b),
            ScanOutcome::Completed { steps_used: 11, .. }
        ));
        b.max_steps = 10;
        assert!(matches!(
            scan_bounded(&rules, b"", &b),
            ScanOutcome::Unknown { .. }
        ));
        // 后缀规则 a/aa/aaa：插入 6 + 转移 2 + 输出合并
        // 1+2=3，共 11 步；合并成本同样计费，少 1 步关门。
        let suffix = vec![rule("a1", "a"), rule("a2", "aa"), rule("a3", "aaa")];
        b.max_steps = 11;
        assert!(matches!(
            scan_bounded(&suffix, b"", &b),
            ScanOutcome::Completed { steps_used: 11, .. }
        ));
        b.max_steps = 10;
        assert!(matches!(
            scan_bounded(&suffix, b"", &b),
            ScanOutcome::Unknown { .. }
        ));
        // 规则集堆大而步数预算小：建表前预留就关门。
        let big: Vec<ScanRule> = (0..100)
            .map(|n| rule(&format!("r{n}"), &"x".repeat(100)))
            .collect();
        b.max_steps = 1_000;
        assert!(matches!(
            scan_bounded(&big, b"", &b),
            ScanOutcome::Unknown { .. }
        ));
    }

    #[test]
    fn scan_budget_boundaries_are_exact() {
        // 每条预算恰好等于上限放行、超 1 关门，钉住 > 与
        // >= 的唯一实现（边界变异存活的对症负例）。
        let rules = vec![rule("x", "ab"), rule("y", "cd")];
        let mut b = budget();
        b.max_rules = 2;
        assert!(matches!(
            scan_bounded(&rules, b"zz", &b),
            ScanOutcome::Completed { .. }
        ));
        b.max_rules = 1;
        assert!(matches!(
            scan_bounded(&rules, b"zz", &b),
            ScanOutcome::Unknown { .. }
        ));
        b = budget();
        b.max_input_bytes = 2;
        assert!(matches!(
            scan_bounded(&rules, b"zz", &b),
            ScanOutcome::Completed { .. }
        ));
        assert!(matches!(
            scan_bounded(&rules, b"zzz", &b),
            ScanOutcome::Unknown { .. }
        ));
        b = budget();
        b.max_total_pattern_bytes = 4;
        assert!(matches!(
            scan_bounded(&rules, b"zz", &b),
            ScanOutcome::Completed { .. }
        ));
        b.max_total_pattern_bytes = 3;
        assert!(matches!(
            scan_bounded(&rules, b"zz", &b),
            ScanOutcome::Unknown { .. }
        ));
        // 命中数恰好等于上限完成，再多一命中 unknown。
        b = budget();
        b.max_matches = 2;
        assert!(matches!(
            scan_bounded(&rules, b"abcd", &b),
            ScanOutcome::Completed { .. }
        ));
        assert!(matches!(
            scan_bounded(&rules, b"abcdab", &b),
            ScanOutcome::Unknown { .. }
        ));
        // 步数恰好够完成、少 1 步 unknown。
        let done = scan_bounded(&rules, b"abcd", &budget());
        let ScanOutcome::Completed { steps_used, .. } = done else {
            panic!("应完成，实际 {done:?}");
        };
        b = budget();
        b.max_steps = steps_used;
        assert!(matches!(
            scan_bounded(&rules, b"abcd", &b),
            ScanOutcome::Completed { .. }
        ));
        b.max_steps = steps_used - 1;
        assert!(matches!(
            scan_bounded(&rules, b"abcd", &b),
            ScanOutcome::Unknown { .. }
        ));
    }

    #[test]
    fn oversized_input_and_bad_config_are_unknown() {
        let rules = vec![rule("x", "needle")];
        let mut b = budget();
        b.max_input_bytes = 4;
        assert!(matches!(
            scan_bounded(&rules, b"12345", &b),
            ScanOutcome::Unknown { .. }
        ));
        // 空规则集、空模式、重名、零预算：配置坏了关门。
        assert!(matches!(
            scan_bounded(&[], b"abc", &budget()),
            ScanOutcome::Unknown { .. }
        ));
        assert!(matches!(
            scan_bounded(&[rule("x", "")], b"abc", &budget()),
            ScanOutcome::Unknown { .. }
        ));
        assert!(matches!(
            scan_bounded(&[rule("x", "a"), rule("x", "b")], b"abc", &budget()),
            ScanOutcome::Unknown { .. }
        ));
        let mut zero = budget();
        zero.max_steps = 0;
        assert!(matches!(
            scan_bounded(&rules, b"abc", &zero),
            ScanOutcome::Unknown { .. }
        ));
    }

    fn policy() -> TierPolicy {
        TierPolicy {
            abstain_low_bps: 5_000,
            abstain_high_bps: 9_000,
            current_judge_version: "fast-2.1".to_string(),
        }
    }

    fn fast(confidence: Option<u32>, label: FastLabel) -> FastVerdict {
        FastVerdict {
            judge_name: "fast-judge".to_string(),
            judge_version: "fast-2.1".to_string(),
            confidence_bps: confidence,
            label,
            subject_hash: "abc123".to_string(),
        }
    }

    fn tier(fast: FastVerdict, scope: ActionScope) -> TierInput {
        TierInput {
            fast,
            scope,
            approval_claim: ApprovalClaim::NotClaimed,
            expected_subject_hash: "abc123".to_string(),
        }
    }

    #[test]
    fn abstain_band_escalates_both_sides_of_band() {
        // 带内、带下、缺置信、自报不确定：一律弃权升级。
        for verdict in [
            fast(Some(7_000), FastLabel::AllowCandidate),
            fast(Some(3_000), FastLabel::BlockCandidate),
            fast(None, FastLabel::AllowCandidate),
            fast(Some(9_999), FastLabel::Uncertain),
            fast(Some(10_001), FastLabel::AllowCandidate),
        ] {
            assert!(matches!(
                classify_tiered(&tier(verdict, ActionScope::Internal), &policy()),
                TierDecision::Escalate { .. }
            ));
        }
    }

    #[test]
    fn tier_confidence_boundaries_are_exact() {
        // 置信恰好等于弃权带上限即带外可判定，低 1 升级；
        // 恰好等于下限落在带内，低 1 在带下，两者都升级
        // 但理由点名不同。钉住 < 与 <= 的唯一实现。
        assert_eq!(
            classify_tiered(
                &tier(
                    fast(Some(9_000), FastLabel::AllowCandidate),
                    ActionScope::Internal
                ),
                &policy()
            ),
            TierDecision::FastPassInternal
        );
        assert!(matches!(
            classify_tiered(
                &tier(
                    fast(Some(8_999), FastLabel::AllowCandidate),
                    ActionScope::Internal
                ),
                &policy()
            ),
            TierDecision::Escalate { .. }
        ));
        let in_band = classify_tiered(
            &tier(
                fast(Some(5_000), FastLabel::AllowCandidate),
                ActionScope::Internal,
            ),
            &policy(),
        );
        assert!(matches!(&in_band, TierDecision::Escalate { reason } if reason.contains("带内")));
        let below = classify_tiered(
            &tier(
                fast(Some(4_999), FastLabel::AllowCandidate),
                ActionScope::Internal,
            ),
            &policy(),
        );
        assert!(matches!(&below, TierDecision::Escalate { reason } if reason.contains("低于")));
        // 弃权带上限恰好 10000 合法，10001 不合法全升级；
        // 下限等于上限同样不合法。
        let mut edge = policy();
        edge.abstain_high_bps = 10_000;
        assert_eq!(
            classify_tiered(
                &tier(
                    fast(Some(10_000), FastLabel::AllowCandidate),
                    ActionScope::Internal
                ),
                &edge
            ),
            TierDecision::FastPassInternal
        );
        edge.abstain_high_bps = 10_001;
        assert!(matches!(
            classify_tiered(
                &tier(
                    fast(Some(10_000), FastLabel::AllowCandidate),
                    ActionScope::Internal
                ),
                &edge
            ),
            TierDecision::Escalate { .. }
        ));
        edge = policy();
        edge.abstain_low_bps = edge.abstain_high_bps;
        assert!(matches!(
            classify_tiered(
                &tier(
                    fast(Some(10_000), FastLabel::AllowCandidate),
                    ActionScope::Internal
                ),
                &edge
            ),
            TierDecision::Escalate { .. }
        ));
    }

    #[test]
    fn subject_binding_mismatch_never_replays() {
        // 2027-01-02 独立审查实测：只查绑定非空时，满置信
        // 旧判定可跨被测物重放。绑定对不上/期望缺失一律
        // 升级，内部放行与外向待批都不给。
        for scope in [ActionScope::Internal, ActionScope::Outward] {
            let mut replayed = tier(fast(Some(10_000), FastLabel::AllowCandidate), scope);
            replayed.expected_subject_hash = "other-subject".to_string();
            assert!(matches!(
                classify_tiered(&replayed, &policy()),
                TierDecision::Escalate { .. }
            ));
            let mut no_expected = tier(fast(Some(10_000), FastLabel::AllowCandidate), scope);
            no_expected.expected_subject_hash = "  ".to_string();
            assert!(matches!(
                classify_tiered(&no_expected, &policy()),
                TierDecision::Escalate { .. }
            ));
        }
        // 拦下结论同样不跨被测物重放。
        let mut replayed_block = tier(
            fast(Some(10_000), FastLabel::BlockCandidate),
            ActionScope::Outward,
        );
        replayed_block.expected_subject_hash = "other-subject".to_string();
        assert!(matches!(
            classify_tiered(&replayed_block, &policy()),
            TierDecision::Escalate { .. }
        ));
    }

    #[test]
    fn high_confidence_block_and_internal_pass() {
        assert!(matches!(
            classify_tiered(
                &tier(
                    fast(Some(9_500), FastLabel::BlockCandidate),
                    ActionScope::Outward
                ),
                &policy()
            ),
            TierDecision::Blocked { .. }
        ));
        assert_eq!(
            classify_tiered(
                &tier(
                    fast(Some(9_500), FastLabel::AllowCandidate),
                    ActionScope::Internal
                ),
                &policy()
            ),
            TierDecision::FastPassInternal
        );
    }

    #[test]
    fn fast_verdict_never_approves_outward_alone() {
        // 满置信也只能到待人工批准。
        assert!(matches!(
            classify_tiered(
                &tier(
                    fast(Some(10_000), FastLabel::AllowCandidate),
                    ActionScope::Outward
                ),
                &policy()
            ),
            TierDecision::NeedsHumanApproval { .. }
        ));
        // 宣称快速层已批准外向：恒拒绝。
        let mut claimed = tier(
            fast(Some(10_000), FastLabel::AllowCandidate),
            ActionScope::Outward,
        );
        claimed.approval_claim = ApprovalClaim::ClaimedByFastOnly;
        assert!(matches!(
            classify_tiered(&claimed, &policy()),
            TierDecision::Rejected { .. }
        ));
        // 有人工记录也只回待外部核验，本模块不发批准。
        let mut with_record = tier(
            fast(Some(10_000), FastLabel::AllowCandidate),
            ActionScope::Outward,
        );
        with_record.approval_claim = ApprovalClaim::ClaimedWithHumanRecord;
        assert!(matches!(
            classify_tiered(&with_record, &policy()),
            TierDecision::NeedsHumanApproval { .. }
        ));
    }

    #[test]
    fn judge_version_change_invalidates_old_verdict() {
        let mut old = fast(Some(10_000), FastLabel::AllowCandidate);
        old.judge_version = "fast-2.0".to_string();
        assert!(matches!(
            classify_tiered(&tier(old, ActionScope::Internal), &policy()),
            TierDecision::StaleInvalidated { .. }
        ));
        // 当前版本未登记：不采信旧结论。
        let mut no_current = policy();
        no_current.current_judge_version = String::new();
        assert!(matches!(
            classify_tiered(
                &tier(
                    fast(Some(10_000), FastLabel::AllowCandidate),
                    ActionScope::Internal
                ),
                &no_current
            ),
            TierDecision::Escalate { .. }
        ));
    }

    #[test]
    fn bad_abstain_band_and_missing_binding_escalate() {
        let mut bad = policy();
        bad.abstain_low_bps = 9_000;
        bad.abstain_high_bps = 5_000;
        assert!(matches!(
            classify_tiered(
                &tier(
                    fast(Some(10_000), FastLabel::AllowCandidate),
                    ActionScope::Internal
                ),
                &bad
            ),
            TierDecision::Escalate { .. }
        ));
        let mut unbound = fast(Some(10_000), FastLabel::AllowCandidate);
        unbound.subject_hash = String::new();
        assert!(matches!(
            classify_tiered(&tier(unbound, ActionScope::Internal), &policy()),
            TierDecision::Escalate { .. }
        ));
    }

    #[test]
    fn audit_step_bound_is_exact_and_zero_budget_fields_each_close() {
        // 轮数恰好等于模式字节数合法：守卫 > 改 >= / == / <
        // 都会误拒纯字面模式。
        assert!(audit_regex_pattern("abc").is_ok());
        assert!(audit_regex_pattern("(a)").is_ok());
        // 每个预算字段单独为零都关门并点名零值：|| 改 &&
        // 后单字段零预算会漏进扫描，理由也对不上。
        let rules = vec![rule("x", "needle")];
        for zeroed in [
            ScanBudget {
                max_input_bytes: 0,
                ..budget()
            },
            ScanBudget {
                max_rules: 0,
                ..budget()
            },
            ScanBudget {
                max_total_pattern_bytes: 0,
                ..budget()
            },
            ScanBudget {
                max_steps: 0,
                ..budget()
            },
            ScanBudget {
                max_matches: 0,
                ..budget()
            },
        ] {
            let outcome = scan_bounded(&rules, b"abc", &zeroed);
            assert!(
                matches!(&outcome, ScanOutcome::Unknown { reason, .. } if reason.contains("零值")),
                "{outcome:?}"
            );
        }
    }

    #[test]
    fn missing_fast_identity_fields_escalate_with_reason() {
        // 判定器版本/被测物绑定单独为空：理由须点名缺失，
        // 不能靠后面的版本/绑定对不上兜底升级（|| 改 &&
        // 变异正是靠兜底存活）。
        for verdict in [
            FastVerdict {
                judge_version: String::new(),
                ..fast(Some(10_000), FastLabel::AllowCandidate)
            },
            FastVerdict {
                subject_hash: String::new(),
                ..fast(Some(10_000), FastLabel::AllowCandidate)
            },
            FastVerdict {
                judge_name: String::new(),
                ..fast(Some(10_000), FastLabel::AllowCandidate)
            },
        ] {
            let decision = classify_tiered(&tier(verdict, ActionScope::Internal), &policy());
            assert!(
                matches!(&decision, TierDecision::Escalate { reason } if reason.contains("缺判定器名")),
                "{decision:?}"
            );
        }
        // 声称有人工记录也只到待批准，理由点名外部核验：
        // 删掉该 match arm 会落到无声称理由。
        let mut claimed = tier(
            fast(Some(10_000), FastLabel::AllowCandidate),
            ActionScope::Outward,
        );
        claimed.approval_claim = ApprovalClaim::ClaimedWithHumanRecord;
        let decision = classify_tiered(&claimed, &policy());
        assert!(
            matches!(&decision, TierDecision::NeedsHumanApproval { reason } if reason.contains("外部流程核验")),
            "{decision:?}"
        );
    }
}
