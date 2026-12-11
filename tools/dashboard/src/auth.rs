//! HTTP Basic sign-in with one shared password (`TFS_DASH_PASSWORD`). The user name is
//! ignored. The dashboard shows IPs and account links, so every page is behind it.

use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::AppState;

/// Compare without stopping at the first different byte.
fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The password from an `Authorization: Basic …` header value.
pub fn basic_password(header_value: &str) -> Option<String> {
    let encoded = header_value.strip_prefix("Basic ")?;
    let decoded = STANDARD.decode(encoded.trim()).ok()?;
    let text = String::from_utf8(decoded).ok()?;
    let (_user, password) = text.split_once(':')?;
    Some(password.to_string())
}

pub fn password_matches(header_value: Option<&str>, expected: &str) -> bool {
    header_value
        .and_then(basic_password)
        .is_some_and(|given| same_bytes(given.as_bytes(), expected.as_bytes()))
}

pub async fn require_password(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let given = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    if password_matches(given, &state.password) {
        return next.run(req).await;
    }
    let mut response = (StatusCode::UNAUTHORIZED, "Sign in required.").into_response();
    response.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static(r#"Basic realm="TFS Rust dashboard", charset="UTF-8""#),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header_for(user_and_password: &str) -> String {
        format!("Basic {}", STANDARD.encode(user_and_password))
    }

    #[test]
    fn the_right_password_passes_with_any_user_name() {
        assert!(password_matches(
            Some(&header_for("admin:s3cret")),
            "s3cret"
        ));
        assert!(password_matches(Some(&header_for(":s3cret")), "s3cret"));
        assert!(password_matches(Some(&header_for("a:pa:ss")), "pa:ss"));
    }

    #[test]
    fn a_wrong_missing_or_malformed_header_is_refused() {
        assert!(!password_matches(Some(&header_for("admin:nope")), "s3cret"));
        assert!(!password_matches(
            Some(&header_for("admin:s3cre")),
            "s3cret"
        ));
        assert!(!password_matches(None, "s3cret"));
        assert!(!password_matches(Some("Bearer abc"), "s3cret"));
        assert!(!password_matches(Some("Basic !!!"), "s3cret"));
    }
}
