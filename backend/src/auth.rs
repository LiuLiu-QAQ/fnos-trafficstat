//! 管理身份校验。
//!
//! 只信任飞牛统一网关转发的身份 Header：
//! - `X-Trim-Userid`：登录用户 ID
//! - `X-Trim-Isadmin`：是否管理员（`true`，大小写不敏感）
//! - `X-Trim-Username`：登录用户名
//!
//! ## 信任边界
//!
//! 客户端直接访问服务端口时也能伪造同名 Header，因此部署上必须让本端口只经
//! 统一网关暴露（见 docs/public-api.md 的公网边界一节）。应用侧在此前提下
//! 校验管理员标志；两个条件缺一即视为匿名，管理接口返回 403。

use axum::http::HeaderMap;

/// 判断请求是否来自受保护网关通道的已登录管理员。
pub fn gateway_admin(headers: &HeaderMap) -> bool {
    let uid = headers
        .get("x-trim-userid")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string();
    let is_admin = headers
        .get("x-trim-isadmin")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .eq_ignore_ascii_case("true");

    !uid.is_empty() && is_admin
}
