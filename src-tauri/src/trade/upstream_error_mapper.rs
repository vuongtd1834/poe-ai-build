//! Map HTTP status/body/transport failures to `AppError` (spec §9).
use crate::AppError;

/// GGG error body: `{"error":{"code":..,"message":".."}}`.
fn ggg_message(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    v.get("error")?.get("message")?.as_str().map(str::to_string)
}

/// Non-2xx (non-429) response -> Upstream with GGG message when present.
pub fn map_status_error(status: u16, body: &str) -> AppError {
    let message = ggg_message(body).unwrap_or_else(|| {
        let snippet: String = body.chars().take(200).collect();
        if snippet.trim().is_empty() {
            format!("HTTP {status}")
        } else {
            snippet
        }
    });
    AppError::Upstream { status, message }
}

pub fn map_transport_error(e: reqwest::Error) -> AppError {
    let message = if e.is_timeout() {
        "request timed out".to_string()
    } else {
        // Strip URL: it can embed league/query ids; keep error class only.
        e.without_url().to_string()
    };
    AppError::Network { message }
}

pub fn map_parse_error(what: &str, e: impl std::fmt::Display) -> AppError {
    AppError::Parse {
        message: format!("{what}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_ggg_message() {
        let e = map_status_error(
            400,
            r#"{"error":{"code":2,"message":"Query is too complex"}}"#,
        );
        assert!(
            matches!(e, AppError::Upstream { status: 400, ref message } if message == "Query is too complex")
        );
    }

    #[test]
    fn falls_back_to_body_or_status() {
        assert!(
            matches!(map_status_error(502, ""), AppError::Upstream { ref message, .. } if message == "HTTP 502")
        );
        assert!(
            matches!(map_status_error(500, "oops"), AppError::Upstream { ref message, .. } if message == "oops")
        );
    }
}
