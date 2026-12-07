//! `crate::sort::` 的转发（W033）。
//!
//! W036 把这层转发删掉了，但那时候视图侧也已经全改成 `crate::select::sort::`，
//! 于是「不改视图也能编」这条退路只剩在 `select/sort.rs` 的文档里，没有一个真的
//! 能编过的第二入口。排序的状态（键 + 方向）在 W033 里加完，这里补回一行转发：
//! 还没改的调用方写着 `crate::sort::` 也照样编得过。
//!
//! 只有一行 `pub(crate) use`，不写任何实现——两份实现才是分叉的起点。
//! 删掉这行由接线任务收口。

pub(crate) use crate::select::sort::*;

/// 转发本身也算「用到了实现」。
///
/// 光是 `pub(crate) use` 一行、视图侧又都直接写 `crate::select::sort::` 的时候，
/// rustc 会把它判成 unused import（`-D warnings` 直接红）。这里透过导入名取两个
/// 符号：走的是这条转发而不是模块路径，所以它是一处真的引用，而不是靠 `allow` 静音。
/// 不在 `#[cfg(not(test))]` 里：测试目标同样不该看这条警告。
const _: () = {
    let _ = MODES;
    let _ = Sort::DEFAULT;
};
