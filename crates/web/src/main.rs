//! 前端入口：CSR（客户端渲染），由 trunk 打包成 wasm。
//!
//! 模块分层（依赖只能从上往下）：
//!   views（页面）→ ui（组件）→ select / format / domain（纯函数）
//!   → state（视图状态）→ platform（唯一触碰浏览器 API 的一层）。
//!
//! views / select / platform 等目录现在是骨架，搬迁按 tasks/web_task_graph.json
//! 里的任务逐项推进；每个文件头写着它归哪个任务所有。

mod app;
mod charts;
mod constants;
mod domain;
mod format;
mod model;
mod pager;
mod platform;
mod select;
mod shell;
mod sort;
mod spark;
mod state;
mod ui;
mod verify;
mod views;

fn main() {
    console_error_panic_hook::set_once();
    // 离线壳（W093）：注册在挂载之前，断网打开时第一条状态能在首帧出现；
    // 注册自己异步跑，失败只降级、不挡页面。
    platform::sw::install();
    leptos::mount::mount_to_body(app::App);
}
