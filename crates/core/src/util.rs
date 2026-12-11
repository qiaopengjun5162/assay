//! 时间与文本小工具（不引第三方时间库）。
//!
//! 本模块只剩**两样不能进 wasm 的东西**：依赖系统时钟的 [`now_iso8601`]
//! （`wasm32-unknown-unknown` 上 `SystemTime::now()` 会 panic）与依赖线程的
//! [`parallel_fill`]（wasm 没有线程）。
//!
//! 其余纯函数全部住在 `assay-judge::util` 并在这里 re-export，所以
//! `crate::util::days_from_civil` / `round_to` / `safe_id` / `hex` / `lag_days` …
//! 这些既有调用点一个都不用改。不变量 14 仍然成立：公历→纪元日只有
//! `days_from_civil` 一份实现，只是它现在物理上在 judge 里。

pub use assay_judge::util::{
    civil_from_days, cycle_threshold, days_between, days_from_civil, hex, lag_days,
    parse_update_time, round_to, safe_id, Ymd, BAD_CYCLE,
};

/// 当前时间的 ISO-8601（UTC+8），形如 `2026-11-15T12:30:00+08:00`。
pub fn now_iso8601() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let local = secs + 8 * 3600;
    let days = local.div_euclid(86_400);
    let rem = local.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+08:00",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// 定长槽位的并行收集：多个 worker 从共享游标抢下标，结果按原下标回填。
///
/// 四个跑批入口（audit / explain / evidence / api）原先各写一遍这份骨架。
/// 收尾用 `unwrap_or_else(into_inner)` 而不是 `unwrap`：虽然 `thread::scope`
/// 通常会先把 worker 的 panic 传播出来，但收集函数不该依赖这个时序——
/// 槽位里的 `Option` 已经表达了谁没写，不需要锁再给一次「有人崩过」信号。
///
/// `start` 用于断点续跑：`[0, start)` 的槽位保持 `None` 不动，worker 只处理
/// `[start, len)`。返回 `Vec` 长度恒为 `len`，顺序与输入下标一致，与线程数无关。
///
/// `f` 返回 `None` 表示该条跳过（抓失败、空页等），由调用方决定如何处理空位。
pub fn parallel_fill<T, F>(start: usize, len: usize, threads: usize, f: F) -> Vec<Option<T>>
where
    T: Send,
    F: Fn(usize) -> Option<T> + Send + Sync,
{
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    let cursor = AtomicUsize::new(start);
    // 不用 `vec![None; len]`——那会凭空要求 `T: Clone`，而收集逻辑并不需要。
    let slots: Mutex<Vec<Option<T>>> = Mutex::new((0..len).map(|_| None).collect());
    std::thread::scope(|s| {
        let f = &f;
        for _ in 0..threads.max(1) {
            let cursor = &cursor;
            let slots = &slots;
            s.spawn(move || loop {
                let i = cursor.fetch_add(1, Ordering::SeqCst);
                if i >= len {
                    break;
                }
                slots.lock().unwrap_or_else(|e| e.into_inner())[i] = f(i);
            });
        }
    });
    slots.into_inner().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_fill_keeps_input_order_regardless_of_threads() {
        for threads in [0, 1, 4, 16] {
            let got = parallel_fill(0, 100, threads, |i| Some(i * 2));
            let want: Vec<Option<usize>> = (0..100).map(|i| Some(i * 2)).collect();
            assert_eq!(got, want, "threads={threads} 时下标必须原样回填");
        }
    }

    #[test]
    fn parallel_fill_leaves_none_for_skipped_items() {
        // 偶数跳过：槽位保持 None，不能被邻近线程的结果覆盖。
        let got = parallel_fill(0, 8, 4, |i| (i % 2 == 1).then_some(i));
        assert_eq!(
            got.iter().flatten().copied().collect::<Vec<_>>(),
            vec![1, 3, 5, 7]
        );
        assert_eq!(got[0], None);
        assert_eq!(got[1], Some(1));
    }

    #[test]
    fn parallel_fill_respects_start_for_resume() {
        // 断点续跑：[0,3) 已落盘，这一次只补 [3, 6)。
        let got = parallel_fill(3, 6, 3, Some);
        assert_eq!(got, vec![None, None, None, Some(3), Some(4), Some(5)]);
    }

    // 公历往返 / safe_id / round_to 的断言已随函数搬到 `assay-judge::util`，
    // 这里只留本模块真正拥有的两个函数的测试，避免同一份断言两处维护。

    #[test]
    fn iso_format_shape() {
        let s = now_iso8601();
        assert_eq!(s.len(), 25);
        assert!(s.ends_with("+08:00"));
    }
}
