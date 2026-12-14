// Ẩn cửa sổ console trên Windows khi chạy app; chế độ --mcp và --self-check vẫn dùng stdio.
#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod ai;
mod app;
mod auto;
mod catalog;
mod connectors;
mod google;
mod check;
mod headings;
mod index;
mod log;
mod mcp;
mod mirror;
mod model;
mod passages;
mod search;
mod store;
mod web;

/// Một binary, ba chế độ: app (mặc định), `--mcp` (MCP server stdio), `--self-check` (kiểm tra không cần UI).
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--mcp") {
        #[cfg(windows)]
        attach_console();
        mcp::run();
    } else if args.iter().any(|a| a == "--self-check") {
        #[cfg(windows)]
        attach_console();
        if let Err(e) = check::run() {
            eprintln!("Self-check failed: {e}");
            std::process::exit(1);
        }
    } else {
        app::run();
    }
}

/// Bản release Windows là ứng dụng GUI; gắn lại stdio của tiến trình cha để MCP client đọc được.
#[cfg(windows)]
fn attach_console() {
    extern "system" { fn AttachConsole(id: u32) -> i32; }
    unsafe { AttachConsole(u32::MAX); }
}
