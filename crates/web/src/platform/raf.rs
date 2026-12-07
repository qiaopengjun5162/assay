//! 下一帧调度：把「这一瞬间发生的一串事」压成「下一帧做一次」。
//!
//! 归 W034 所有。滚动事件一帧能来好几次（触控板、滚轮惯性、缩放后的一次拖拽），
//! 每次都直接改信号，就是在一帧里做 N 次渲染，中间那些帧读者看不到，只是把预算
//! 烧在排队上。这里把同一个 [`Frame`] 上排队的活合并成一次：后来的覆盖先来的，
//! 只要还没到帧就被取消。**取最后一次**而不是「都做一遍」——量尺寸、按滚动位置
//! 重算视窗这类活天然幂等，读到最新的位置就够了。
//!
//! 三条口径：
//!
//! 1. **一个 [`Frame`] 同时只有一次排队**。没有这个合并，滚轮连甩 300 次就是 300 个
//!    回调；有了它，一帧最多一次，与事件频率无关。
//! 2. **回调里的异常不吞掉后续帧**：句柄在回调体之前就先清空，闭包第一句出错也不会
//!    把 `Frame` 卡成「永远已排队」。
//! 3. **非 wasm 目标（`cargo test` 的 native 构建）直接就地跑**。`web_sys::window()`
//!    在 native 上是 leaked extern，调了会 panic；测试里的信号与节点查询都还没接上
//!    帧，就地跑一遍才是那些断言想看到的行为。
//!
//! 用 `requestAnimationFrame` 而不是 `setTimeout(0)`：前者与合成帧对齐，滚动时不会
//! 出现「写完了还没画」的撕裂；后者在后台标签页被压到 1s，回来时补一串。

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

/// 排队中的那一件事。换个名字是为了别让 `type_complexity` 在字段上红。
type Job = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;

/// 一个可合并的帧任务槽。
///
/// 可以 clone：克隆指向同一份排队状态，所以调用方可以在几个事件闭包里各持一份，
/// 同一帧仍然只执行一次。`Drop` 不取消——事件闭包活得比组件短是常态，取消交给
/// [`Frame::cancel`] 由 `on_cleanup` 显式调。
///
/// 内部用 `Arc` + `AtomicI32` 而不是 `Rc` + `Cell`：`on_cleanup` 的闭包要求
/// `Send + Sync`，`Rc` 过不去。代价是无锁的那一半（句柄）仍在同一个线程上跑，
/// 真正的活也只有一次。
#[derive(Clone, Default)]
pub struct Frame {
    /// 排队中的帧号，0 表示没有。原子而不是 `Cell`，就为了让 `Frame` 是 `Send`。
    handle: Arc<AtomicI32>,
    job: Job,
}

impl Frame {
    /// 空槽。第一次 [`schedule`](Self::schedule) 之前什么也不做。
    pub fn new() -> Self {
        Self::default()
    }

    /// 排进下一帧。已经排过就只把活换掉，不再多排一次。
    pub fn schedule(&self, f: impl FnOnce() + Send + 'static) {
        self.set(f);
        if self.handle.load(Ordering::Relaxed) != 0 {
            return;
        }
        if !cfg!(target_arch = "wasm32") {
            self.run();
            return;
        }
        let Some(win) = web_sys::window() else {
            // 没有 window 的宿主（构建脚本里的字符串渲染）就地跑，别把活丢掉。
            self.run();
            return;
        };
        let handle = self.handle.clone();
        let job = self.job.clone();
        let cb = Closure::once_into_js(move || {
            // 先清句柄再执行：闭包里 panic 也不会留下一个「永远已排队」的槽。
            handle.store(0, Ordering::Relaxed);
            let f = job.lock().ok().and_then(|mut slot| slot.take());
            if let Some(f) = f {
                f();
            }
        });
        match win.request_animation_frame(cb.unchecked_ref()) {
            Ok(id) => self.handle.store(id, Ordering::Relaxed),
            // 排不上（页面正在卸载）就当场做完，好过留一个永远不跑的活。
            Err(_) => self.run(),
        }
    }

    /// 只换活、不排帧。合并语义的唯一一处实现，也是 native 下唯一能直接测到的部分。
    fn set(&self, f: impl FnOnce() + Send + 'static) {
        match self.job.lock() {
            Ok(mut slot) => *slot = Some(Box::new(f)),
            Err(poison) => *poison.into_inner() = Some(Box::new(f)),
        }
    }

    /// 取走并执行当前排队的活。只给内部与 native 分支用。
    fn run(&self) {
        self.handle.store(0, Ordering::Relaxed);
        let f = self.job.lock().ok().and_then(|mut slot| slot.take());
        if let Some(f) = f {
            f();
        }
    }

    /// 撤掉还没跑的活。
    pub fn cancel(&self) {
        let id = self.handle.swap(0, Ordering::Relaxed);
        if id != 0 && cfg!(target_arch = "wasm32") {
            if let Some(win) = web_sys::window() {
                let _ = win.cancel_animation_frame(id);
            }
        }
        if let Ok(mut slot) = self.job.lock() {
            *slot = None;
        }
    }

    /// 这一帧有没有活排着（自测用：合并语义靠它判）。
    pub fn pending(&self) -> bool {
        self.handle.load(Ordering::Relaxed) != 0
            || self.job.lock().map(|slot| slot.is_some()).unwrap_or(false)
    }
}

// `pending` 只有自测在调：编译期点名，别为它加 lint 例外（同 ui/segmented.rs 的写法）。
#[cfg(not(test))]
const _: () = {
    let _ = Frame::pending;
    let _ = Frame::new;
    let _ = Frame::cancel;
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// native 上没有帧，必须就地跑——否则测试里排了活等到天亮也不会执行。
    #[test]
    fn native_runs_immediately() {
        let hit = Arc::new(AtomicUsize::new(0));
        let f = Frame::new();
        let c = hit.clone();
        f.schedule(move || {
            c.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(
            hit.load(Ordering::Relaxed),
            1,
            "native 目标上排队的活要就地执行"
        );
        assert!(!f.pending(), "跑完之后槽要空着");
    }

    /// 后一次覆盖前一次：同一帧只做最后一件事。
    ///
    /// native 上 `schedule` 是就地跑的，观察不到排队，所以直接测「换活」这一步：
    /// 排三次活、跑一次，只有最后一件被执行。
    #[test]
    fn last_job_wins() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let f = Frame::new();
        for n in 0..3 {
            let s = seen.clone();
            f.set(move || s.lock().expect("锁").push(n));
        }
        assert!(
            seen.lock().expect("锁").is_empty(),
            "set 只该换活，不该就地执行"
        );
        f.run();
        assert_eq!(
            *seen.lock().expect("锁"),
            vec![2],
            "同一帧里后来的活要盖掉先来的"
        );
    }

    /// 撤掉之后槽要能重新排，且不会留下已排队标记。
    #[test]
    fn cancel_clears_the_slot() {
        let hit = Arc::new(AtomicUsize::new(0));
        let f = Frame::new();
        let c = hit.clone();
        f.schedule(move || {
            c.fetch_add(1, Ordering::Relaxed);
        });
        f.cancel();
        assert!(!f.pending());
        let c2 = hit.clone();
        f.schedule(move || {
            c2.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(hit.load(Ordering::Relaxed), 2, "撤掉之后槽要能再排");
    }
}
