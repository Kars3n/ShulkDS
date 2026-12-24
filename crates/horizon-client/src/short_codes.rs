//! Client for the optional ShulkDS short invite code Cloudflare Worker (`packaging/short-codes/`).
//! Maps random 6-char codes (`K7Q-M4X`) or optional custom codes (`CRAFT`) to full peer-to-peer
//! `horizon-friends` invite codes. When no service URL is configured, CavernDS falls back cleanly
//! to the standard long invite code.

use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(6);
pub const DEFAULT_SERVICE_URL: &str = "https://shulkds-short-codes.shulkds.workers.dev";

/// Result of registering a short code on the lookup Worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredCode {
    pub code: String,
    pub delete_token: String,
    pub single_use: bool,
}

/// Configured short-code Worker base URL (`SHULKDS_SHORT_CODE_URL`, `shortCodeUrl` in
/// `horizon.txt`, or [`DEFAULT_SERVICE_URL`]).
pub fn service_url() -> Option<String> {
    if let Ok(url) = std::env::var("SHULKDS_SHORT_CODE_URL") {
        let trimmed = url.trim().trim_end_matches('/');
        if trimmed.eq_ignore_ascii_case("off") || trimmed.eq_ignore_ascii_case("none") {
            return None;
        }
        if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
            return Some(trimmed.to_owned());
        }
    }
    if let Ok(dir) = std::env::current_dir()
        && let Some(val) = crate::ui_theme::preference(&dir, "shortCodeUrl")
    {
        let trimmed = val.trim().trim_end_matches('/');
        if trimmed.eq_ignore_ascii_case("off") || trimmed.eq_ignore_ascii_case("none") {
            return None;
        }
        if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
            return Some(trimmed.to_owned());
        }
    }
    Some(DEFAULT_SERVICE_URL.to_owned())
}

/// Normalizes a short or custom code (`4..=16` ASCII letters or digits, stripping dashes/spaces) to uppercase.
pub fn normalize_code(raw: &str) -> Option<String> {
    let code: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if !(4..=16).contains(&code.len()) {
        return None;
    }
    if !code
        .bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return None;
    }
    Some(code)
}

/// True when `raw` looks like a short/custom lookup code rather than a full peer-to-peer invite code.
pub fn is_short_code(raw: &str) -> bool {
    normalize_code(raw).is_some()
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent("CavernDS/1.0")
        .timeout_connect(TIMEOUT)
        .timeout_read(TIMEOUT)
        .timeout_write(TIMEOUT)
        .build()
}

fn parse_error(resp: ureq::Response, fallback: &str) -> String {
    if let Ok(body) = resp.into_string()
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(&body)
        && let Some(msg) = v["error"].as_str()
    {
        return msg.to_owned();
    }
    fallback.to_owned()
}

/// Register `invite` under either a random 6-char code or an optional `custom_code`.
pub fn register(
    base_url: &str,
    invite: &str,
    custom_code: Option<&str>,
    single_use: bool,
) -> Result<RegisteredCode, String> {
    let endpoint = format!("{}/api/codes", base_url.trim_end_matches('/'));
    let mut payload = serde_json::json!({
        "invite": invite,
        "single_use": single_use,
    });
    if let Some(raw) = custom_code.map(str::trim).filter(|s| !s.is_empty()) {
        let normalized = normalize_code(raw)
            .ok_or_else(|| "Custom code must be 4-16 letters, numbers, or dashes.".to_owned())?;
        payload["code"] = serde_json::Value::String(normalized);
    }
    match agent()
        .post(&endpoint)
        .set("Content-Type", "application/json")
        .send_json(payload)
    {
        Ok(resp) => {
            let v: serde_json::Value = resp
                .into_json()
                .map_err(|e| format!("Invalid response from short code service: {e}"))?;
            let code = v["code"]
                .as_str()
                .ok_or_else(|| "Missing code in short code response".to_owned())?
                .to_owned();
            let delete_token = v["delete_token"].as_str().unwrap_or("").to_owned();
            Ok(RegisteredCode {
                code,
                delete_token,
                single_use: v["single_use"].as_bool().unwrap_or(single_use),
            })
        }
        Err(ureq::Error::Status(_, resp)) => Err(parse_error(resp, "Could not create short code.")),
        Err(e) => Err(format!("Short code service unavailable: {e}")),
    }
}

/// Resolve a short/custom code into the full `horizon-friends` invite code.
pub fn resolve(base_url: &str, raw_code: &str) -> Result<String, String> {
    let code = normalize_code(raw_code).ok_or_else(|| "Invalid short code format.".to_owned())?;
    let endpoint = format!("{}/api/codes/{code}", base_url.trim_end_matches('/'));
    match agent().get(&endpoint).call() {
        Ok(resp) => {
            let v: serde_json::Value = resp
                .into_json()
                .map_err(|e| format!("Invalid response from short code service: {e}"))?;
            v["invite"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "Missing invite in short code response.".to_owned())
        }
        Err(ureq::Error::Status(404, resp)) => Err(parse_error(
            resp,
            "Code not found, expired, or already used.",
        )),
        Err(ureq::Error::Status(_, resp)) => Err(parse_error(resp, "Could not look up code.")),
        Err(e) => Err(format!("Short code service unavailable: {e}")),
    }
}

/// Release an active code on the Worker when the host stops sharing (best-effort).
pub fn release(base_url: &str, code: &str, delete_token: &str) {
    if delete_token.is_empty() {
        return;
    }
    let Some(normalized) = normalize_code(code) else {
        return;
    };
    let endpoint = format!("{}/api/codes/{normalized}", base_url.trim_end_matches('/'));
    let _ = agent()
        .delete(&endpoint)
        .set("Authorization", &format!("Bearer {delete_token}"))
        .call();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_and_detect_short_codes() {
        assert_eq!(normalize_code("  k7q-m4x "), Some("K7QM4X".to_owned()));
        assert_eq!(normalize_code("craft"), Some("CRAFT".to_owned()));
        assert_eq!(normalize_code("abc"), None);
        assert_eq!(normalize_code("bad code!"), None);
        assert!(is_short_code("K7Q-M4X"));
        assert!(!is_short_code(
            "0ADXV-FEMS3-JDVAK-QW5HY-R127F-YD0C1-60N00-TM1H6-01041-D4H9W-088ZP-GZZZ6-62B56-5X0"
        ));
    }
}
