//! 本地静态服务器：只读、单线程、固定 MIME，拒绝路径穿越。
//!
//! 用途是 `just web` 之后在浏览器里看构建产物，不是生产服务。
//! 路径穿越靠 `canonicalize` + `starts_with(root)` 拦——两者缺一不可：
//! 只做字符串前缀比较会让 `root-evil/` 通过，只 canonicalize 不比较则什么都能读。

use std::path::Path;

/// 极简静态服务器：只读文件、固定 MIME、拒绝路径穿越。
pub(crate) fn serve(dir: &str, port: u16) -> assay_core::Result<()> {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let root = std::fs::canonicalize(dir)?;
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    println!("serving {} on http://127.0.0.1:{port}", root.display());
    for stream in listener.incoming() {
        let mut stream = match stream {
            Ok(s) => s,
            Err(_) => continue,
        };
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).unwrap_or(0);
        if n == 0 {
            continue;
        }
        let req = String::from_utf8_lossy(&buf[..n]);
        let path = req
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .unwrap_or("/");
        let path = path.split('?').next().unwrap_or("/");
        let mut rel = path.trim_start_matches('/').to_string();
        if rel.is_empty() {
            rel = "index.html".into();
        }
        let mut target = std::fs::canonicalize(root.join(&rel)).ok();
        // 目录请求回落到 index.html（GitHub Pages 也是这个行为）
        if let Some(p) = target.clone() {
            if p.is_dir() {
                target = std::fs::canonicalize(p.join("index.html")).ok();
            }
        }
        let (status, body, mime) = match target {
            Some(p) if p.starts_with(&root) && p.is_file() => {
                ("200 OK", std::fs::read(&p).unwrap_or_default(), mime_of(&p))
            }
            _ => ("404 Not Found", b"not found".to_vec(), "text/plain"),
        };
        let header = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(header.as_bytes());
        let _ = stream.write_all(&body);
    }
    Ok(())
}

fn mime_of(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "application/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "md" | "markdown" => "text/markdown; charset=utf-8",
        "wasm" => "application/wasm",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        "lean" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}
