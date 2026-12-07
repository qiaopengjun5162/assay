//! 排序：分段控件的取值、方向与比较函数。
//!
//! 从 `src/sort.rs` 搬进来（W036 顺手收口）：`select/` 是「纯判定」的目录，
//! 排序与检索、分面放在一起，`views/` 只负责画。W033 一度在 `src/sort.rs` 留过
//! 一句 `pub(crate) use crate::select::sort::*;` 的转发，给还没改的调用方兜底；
//! 接线时连同 `mod sort` 一起删了——同一层含义留两个入口，就是下一次分叉的起点。
//!
//! 为什么单独抽出来：这是前端唯一一处「比较浮点数」的地方，而浮点比较恰好是
//! 能让**整页白屏**的地方（见下面 `cmp_value` 的注释）。纯函数才能在 native 下用
//! 单测盯住它，而不是等评委在演示现场点出一个白屏。
//!
//! **键与方向分开存**（[`Sort`]）：分段控件改了键之后方向要跟着回落（新键上没有
//! 「仍然是升序」这回事），所以两者绑在同一个结构里由 [`Sort::new`] 一起收窄，
//! 而不是各存一个字符串、让两处各自决定怎么回落。
//!
//! 接线时注意：`ui/table.rs`（W026）里另有一个同名 `Sort`，是列头用的形态
//! （`key: Option<&'static str>`，`None` 表示未排，外加 `aria-sort` 与箭头）。
//! 两者收成一个由接线任务做，本文件不动它——同一时刻改两边，谁后写谁把对方的
//! 改动覆盖掉，且覆盖后照样编得过。

use crate::model::Row;
use std::cmp::Ordering;

/// 分段控件的三个 `value`，也是地址栏 `sort=` 唯一认的三个值。
///
/// 合法值清单只写这一处：`sort_rows` 按它分派行为，目录初始化时按它校验 URL。
/// 分成两份的话，改了这里忘了那里，症状是「控件显示按空值率，实际按问题分排」——
/// 页面上没有任何东西会报错。
pub const MODES: [&str; 3] = ["score", "empty", "lag"];

/// 把任意字符串收窄成三个合法模式之一，认不出来就是 `score`。
pub fn coerce_mode(raw: &str) -> &'static str {
    MODES
        .iter()
        .copied()
        .find(|m| *m == raw)
        .unwrap_or(MODES[0])
}

/// 排序方向的两个合法写法，也是地址栏 `dir=` 唯一认的两个值。
pub const DIRS: [&str; 2] = ["desc", "asc"];

/// 排序方向。默认降序：三个键上「更靠前」都是数值更大的一头
/// （问题分更高、空值率更高、停更更久），升序是读者主动翻过来的另一面。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Desc,
    Asc,
}

impl Dir {
    /// 认不出来就是默认方向。与 `coerce_mode` 同一套口径：宁可排成默认顺序，
    /// 也不让一个手写的 `dir=` 把页面排空。
    pub fn coerce(raw: &str) -> Dir {
        if raw == DIRS[1] {
            Dir::Asc
        } else {
            Dir::Desc
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Dir::Desc => DIRS[0],
            Dir::Asc => DIRS[1],
        }
    }

    /// 翻转。空值率这一列单列成 `[dir]` 参数，正是因为「翻过去」是常见动作，
    /// 而翻转后缺失值仍必须落在末位（见 `cmp_value`）。
    pub fn flipped(self) -> Dir {
        match self {
            Dir::Desc => Dir::Asc,
            Dir::Asc => Dir::Desc,
        }
    }
}

/// 一次排序的完整状态：键 + 方向。
///
/// 两者一起进地址栏、一起出地址栏。分开存的话，「`sort=lag` 但 `dir=` 还是空值率
/// 留下的 `asc`」这种组合没有任何测试会红，读者看到的是「按停更时长，升序」
/// 却读成了「最新的排最后」。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    mode: &'static str,
    dir: Dir,
}

impl Sort {
    /// 默认：按问题分降序，与 `coerce_mode` 的回落是同一个。
    pub const DEFAULT: Sort = Sort {
        mode: MODES[0],
        dir: Dir::Desc,
    };

    /// 收窄成合法状态。两个参数各自经 `coerce_*`，任一处不认识就回落默认值。
    pub fn new(mode: &str, dir: &str) -> Sort {
        Sort {
            mode: coerce_mode(mode),
            dir: Dir::coerce(dir),
        }
    }

    /// 按分段控件的序号取。越界回落默认（焦点停在最后一个再按右键不该把键清空）。
    pub fn from_index(index: usize) -> Sort {
        Sort {
            mode: MODES.get(index).copied().unwrap_or(MODES[0]),
            dir: Dir::Desc,
        }
    }

    /// 当前键在 `MODES` 里的序号，给 roving tabindex 用。键始终是合法值，
    /// `unwrap_or(0)` 只是不让越界变成 panic。
    pub fn index(self) -> usize {
        MODES.iter().position(|m| *m == self.mode).unwrap_or(0)
    }

    pub fn mode(self) -> &'static str {
        self.mode
    }

    pub fn dir(self) -> Dir {
        self.dir
    }

    /// 换一个键并回到默认方向：新键上沿用旧方向是「记得上一列」的错觉。
    pub fn with_mode(self, mode: &str) -> Sort {
        Sort {
            mode: coerce_mode(mode),
            dir: Dir::Desc,
        }
    }

    pub fn flipped(self) -> Sort {
        Sort {
            mode: self.mode,
            dir: self.dir.flipped(),
        }
    }

    /// 就地排。`sort_by` 是稳定排序：同分时保留输入顺序，首屏第一张卡不会
    /// 随构建顺序漂移。
    pub fn apply(self, rows: &mut [Row]) {
        match self.mode {
            "empty" => {
                rows.sort_by(|a, b| cmp_value(Some(a.empty_rate), Some(b.empty_rate), self.dir))
            }
            "lag" => rows.sort_by(|a, b| {
                cmp_value(
                    a.lag_days.map(|d| d as f64),
                    b.lag_days.map(|d| d as f64),
                    self.dir,
                )
            }),
            // `coerce_mode` 只会给出三个值，前面两支已经吃掉两个，剩下的只能是 `score`
            _ => rows.sort_by(|a, b| cmp_value(Some(a.score), Some(b.score), self.dir)),
        }
    }
}

/// 按 `<select>` 的 `value` 降序排。留这条是因为视图侧还有 `<select>` 的调用方；
/// 新代码直接用 [`Sort`]。
pub fn sort_rows(rows: &mut [Row], mode: &str) {
    Sort::new(mode, Dir::Desc.as_str()).apply(rows);
}

/// 带方向的比较，缺失（`None`）与 NaN 一律排末位。
///
/// 用 `total_cmp` 而不是 `partial_cmp().unwrap()`：后者遇到 NaN 会 panic，
/// 在 WASM 里就是整页白屏（不是某个区块降级）。数据里理论上进不了 NaN
/// ——`serde_json` 不接受 NaN 字面量——但这一层的代价是零，没有理由留一条
/// 白屏路径。
///
/// 但 `total_cmp` 单独用还不够：它把 +NaN 排在 +inf **之后**，降序就会让 NaN
/// 抢到榜首。NaN 的含义是「不知道」，不是「最差」——和 `lag_days` 缺失、部门
/// 空值率缺失一样，不能因为不知道就判它第一。
///
/// 升序时同理：`total_cmp` 升序会把 NaN 压到最前，所以「缺失恒末位」要单独写，
/// 不能靠翻转 `Ordering`——翻转会让「不知道」在两种方向下换头，读者翻一下方向
/// 就看见那一批空值率的行全体跑到眼前。
fn cmp_value(a: Option<f64>, b: Option<f64>, dir: Dir) -> Ordering {
    let (a, b) = match (a, b) {
        (Some(a), Some(b)) => (a, b),
        (None, None) => return Ordering::Equal,
        (None, Some(_)) => return Ordering::Greater,
        (Some(_), None) => return Ordering::Less,
    };
    match (a.is_nan(), b.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => match dir {
            Dir::Desc => b.total_cmp(&a),
            Dir::Asc => a.total_cmp(&b),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, score: f64, empty_rate: f64, lag_days: Option<i64>) -> Row {
        Row {
            id: id.into(),
            score,
            empty_rate,
            lag_days,
            ..Default::default()
        }
    }

    fn ids(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn score_desc_is_the_default_mode() {
        let mut v = vec![row("a", 3.0, 0.0, None), row("b", 9.0, 0.0, None)];
        sort_rows(&mut v, "score");
        assert_eq!(ids(&v), ["b", "a"], "下拉框的 value 就是 \"score\"");
        // 未知值不许把页面排成空：仍按分数给出一个顺序
        sort_rows(&mut v, "unknown-mode");
        assert_eq!(ids(&v), ["b", "a"]);
    }

    #[test]
    fn empty_rate_desc() {
        let mut v = vec![row("a", 1.0, 0.10, None), row("b", 9.0, 0.90, None)];
        sort_rows(&mut v, "empty");
        assert_eq!(ids(&v), ["b", "a"], "空值率降序，与分数无关");
    }

    #[test]
    fn lag_desc_puts_unknown_last() {
        let mut v = vec![
            row("none", 1.0, 0.0, None),
            row("old", 1.0, 0.0, Some(800)),
            row("new", 1.0, 0.0, Some(3)),
        ];
        sort_rows(&mut v, "lag");
        assert_eq!(
            ids(&v),
            ["old", "new", "none"],
            "没有更新时间的排最后，不能当成最新"
        );
    }

    /// 回归测试：这行以前是 `partial_cmp().unwrap()`，NaN 会 panic，
    /// 在浏览器里等于整页白屏。改成 `total_cmp` 之后必须不 panic 且顺序稳定。
    #[test]
    fn nan_sorts_last_instead_of_panicking() {
        let mut v = vec![
            row("nan", f64::NAN, f64::NAN, None),
            row("ok", 5.0, 0.5, None),
        ];
        sort_rows(&mut v, "");
        assert_eq!(ids(&v), ["ok", "nan"], "NaN 排最后，而不是炸掉整个页面");

        sort_rows(&mut v, "empty");
        assert_eq!(ids(&v), ["ok", "nan"]);
    }

    /// 同分时的顺序必须稳定：首屏第一张卡就是榜首，同分若随构建顺序漂移，
    /// 讲稿里「这张卡」和实际页面对不上。
    #[test]
    fn ties_keep_input_order() {
        let mut v = vec![
            row("first", 7.0, 0.0, None),
            row("second", 7.0, 0.0, None),
            row("third", 7.0, 0.0, None),
        ];
        sort_rows(&mut v, "");
        assert_eq!(ids(&v), ["first", "second", "third"]);
    }

    /// 方向只有两个写法，别的都回落降序——不是「随便给一个」。
    #[test]
    fn only_asc_is_asc() {
        assert_eq!(Dir::coerce("asc"), Dir::Asc);
        assert_eq!(Dir::coerce("desc"), Dir::Desc);
        for raw in ["", "ASC", "ascending", "up", "1"] {
            assert_eq!(Dir::coerce(raw), Dir::Desc, "{raw}");
        }
        assert_eq!(Dir::Desc.flipped(), Dir::Asc);
        assert_eq!(Dir::Asc.flipped().as_str(), "desc");
    }

    /// 未知键与未知方向各自回落，不会因为一个不认识的值把状态清空。
    #[test]
    fn sort_state_falls_back_on_unknown_input() {
        assert_eq!(Sort::new("xyz", "xyz"), Sort::DEFAULT);
        assert_eq!(Sort::new("", ""), Sort::DEFAULT);
        assert_eq!(Sort::new("lag", "asc").mode(), "lag");
        assert_eq!(Sort::new("lag", "asc").dir(), Dir::Asc);
    }

    /// 序号越界回落默认：焦点在最后一个再按右键，键不能变成非法值。
    #[test]
    fn out_of_range_index_falls_back_to_default() {
        assert_eq!(Sort::from_index(0), Sort::DEFAULT);
        assert_eq!(Sort::from_index(2).mode(), "lag");
        assert_eq!(Sort::from_index(99), Sort::DEFAULT);
        assert_eq!(Sort::from_index(99).index(), 0);
        for (i, m) in MODES.iter().enumerate() {
            assert_eq!(Sort::from_index(i).index(), i, "{m}");
        }
    }

    /// 换键回到降序：新键上沿用旧方向是「记得上一列」的错觉。
    #[test]
    fn switching_key_resets_direction() {
        let s = Sort::new("empty", "asc").with_mode("lag");
        assert_eq!(s.mode(), "lag");
        assert_eq!(s.dir(), Dir::Desc);
    }

    /// 升序确实反过来了，但**缺失与 NaN 仍排在末位**。
    ///
    /// 这条是升序唯一容易写错的地方：翻转 `Ordering` 会把「不知道」从末位翻到
    /// 首位，读者翻一下方向就撞见一整屏没有数据的行。
    #[test]
    fn asc_reverses_but_unknown_stays_last() {
        let mut v = vec![
            row("nan", f64::NAN, f64::NAN, None),
            row("low", 1.0, 0.1, Some(2)),
            row("high", 9.0, 0.9, Some(900)),
        ];
        Sort::new("score", "asc").apply(&mut v);
        assert_eq!(ids(&v), ["low", "high", "nan"], "升序下 NaN 仍在末位");

        Sort::new("empty", "asc").apply(&mut v);
        assert_eq!(ids(&v), ["low", "high", "nan"], "升序下空值率的 NaN 仍末位");

        Sort::new("lag", "asc").apply(&mut v);
        assert_eq!(
            ids(&v),
            ["low", "high", "nan"],
            "升序下缺失的停更天数仍末位"
        );
    }

    /// 两个都缺时相等，混在一堆缺失里也不会互相踩踏（稳定排序保住输入顺序）。
    #[test]
    fn both_missing_is_equal() {
        assert_eq!(cmp_value(None, None, Dir::Desc), Ordering::Equal);
        assert_eq!(cmp_value(None, None, Dir::Asc), Ordering::Equal);
        assert_eq!(
            cmp_value(Some(f64::NAN), Some(f64::NAN), Dir::Asc),
            Ordering::Equal
        );
        assert_eq!(cmp_value(None, Some(1.0), Dir::Asc), Ordering::Greater);
        assert_eq!(cmp_value(Some(1.0), None, Dir::Desc), Ordering::Less);
    }

    /// 翻转方向不能改键。两者混成一个字符串时会写成「翻转顺手也翻了键」。
    #[test]
    fn flip_keeps_the_key() {
        let s = Sort::new("empty", "desc").flipped();
        assert_eq!(s.mode(), "empty");
        assert_eq!(s.dir(), Dir::Asc);
    }
}

/// 这套状态机眼下只有单测与还没接线的分段控件在用：二进制的调用方仍然只走
/// `sort_rows`。逐个点名，别让 `-D warnings` 把整组新 API 当死代码删掉——
/// 删掉之后接线任务会发现「函数不存在」，而不是「这里没写完」。
#[cfg(not(test))]
const _: fn() = || {
    let s = Sort::DEFAULT.flipped().with_mode("empty");
    let _ = s.mode();
    let _ = s.dir();
    let _ = s.index();
    let _ = Sort::from_index(1);
    let _ = Dir::coerce("asc").as_str();
    let _ = Dir::Desc.flipped();
    let _ = DIRS;
};
