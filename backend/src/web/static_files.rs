//! 前端构建产物的静态托管。
//!
//! 兜底路由把 GET 请求的 URI 路径映射到 `www_dir` 下的文件：
//! - 路径先经 [`safe_relative`] 清洗，任何 `..` 段、反斜杠、空字节直接 403，
//!   防止目录穿越读走数据目录等敏感文件；
//! - 目录请求落到其 `index.html`；不存在返回 404；
//! - 一律 `Cache-Control: no-store`——产物带内容哈希，前端发版后不希望
//!   桌面端 iframe 还拿旧缓存。
//!
//! 注意：此处不做百分号解码，带特殊字符的文件名按字面量匹配，
//! 对 Vite 构建产物（`assets/index-<hash>.js` 等）足够。

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::StatusCode;
use axum::response::Response;

use super::text_response;

/// 托管 `www_dir` 下的静态文件（兜底路由处理器）。
pub(crate) async fn serve(www_dir: PathBuf, path: &str) -> Response {
    let Some(relative) = safe_relative(path) else {
        return text_response(403, "403");
    };
    let mut target = www_dir.join(relative);
    if target.is_dir() {
        target = target.join("index.html");
    }
    match tokio::fs::read(&target).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", mime_of(&target))
            .header("Cache-Control", "no-store")
            .body(Body::from(bytes))
            .unwrap_or_else(|_| text_response(500, "读取失败")),
        Err(_) => text_response(404, "404 Not Found"),
    }
}

/// 把 URI 路径清洗成 `www_dir` 内的相对路径。
///
/// 规则：去掉开头的 `/`，丢弃空段与 `.` 段；出现 `..` 段、反斜杠或空字节
/// 一律拒绝（返回 None）。清洗后不可能越出 `www_dir`。
fn safe_relative(path: &str) -> Option<String> {
    if path.contains('\\') || path.contains('\0') {
        return None;
    }
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => continue,
            ".." => return None,
            other => segments.push(other),
        }
    }
    if segments.is_empty() {
        // 根路径落到首页。
        return Some("index.html".to_string());
    }
    Some(segments.join("/"))
}

/// 按扩展名给 Content-Type（构建产物涉及的类型）。
fn mime_of(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_maps_to_index() {
        assert_eq!(safe_relative("/"), Some("index.html".into()));
        assert_eq!(safe_relative(""), Some("index.html".into()));
    }

    #[test]
    fn normal_paths_are_kept() {
        assert_eq!(
            safe_relative("/assets/app.js"),
            Some("assets/app.js".into())
        );
        // 空段与当前目录段被清理。
        assert_eq!(safe_relative("//a/./b"), Some("a/b".into()));
    }

    #[test]
    fn traversal_is_rejected() {
        assert_eq!(safe_relative("/../secret"), None);
        assert_eq!(safe_relative("/a/../../etc/passwd"), None);
        assert_eq!(safe_relative("/a/.."), None);
        assert_eq!(safe_relative("/a\\b"), None);
        assert_eq!(safe_relative("/a\0b"), None);
        // 未做百分号解码，"..%2f" 只是字面量文件名，不构成穿越。
        assert_eq!(safe_relative("/..%2f..%2fx"), Some("..%2f..%2fx".into()));
    }
}
