//! 前端入口：CSR（客户端渲染），由 trunk 打包成 wasm。

mod app;
mod board;
mod charts;
mod constants;
mod dashboard;
mod detail;
mod model;
mod pager;
mod shell;
mod sort;
mod spark;
mod verify;

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(app::App);
}
