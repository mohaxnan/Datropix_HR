//! What an audit row may hold (T-0040 AC-A3, TM-50).
//!
//! - Only CHANGED top-level fields are kept when both before and after are given (data
//!   minimization: an update of one field does not copy the whole record).
//! - A credential or secret field (deny-list below, matched on any `_`/`.`/`-` segment of the key,
//!   at any depth) never keeps its value: before becomes `"[REDACTED]"`, after `"[CHANGED]"`.
//!   Exception: a key whose LAST segment names a policy value about a credential (`…_min_length`,
//!   `…_minutes`, `…_policy`, see `POLICY_SUFFIXES`), e.g. `security.password_min_length`.
//!   PII-class values do not belong in `before`/`after` at all: they go to the encrypted columns
//!   (ADR-0013) through [`crate::pii::record_with_pii`], which applies these same rules first.

use serde_json::{Map, Value};

/// Replaces a deny-listed value in `before`.
pub const REDACTED: &str = "[REDACTED]";
/// Replaces a deny-listed value in `after`: the field changed, the value is not recorded.
pub const CHANGED: &str = "[CHANGED]";

/// Key segments that mark a credential or secret (lower case).
const DENIED_SEGMENTS: [&str; 17] = [
    "password",
    "passcode",
    "passphrase",
    "secret",
    "token",
    "totp",
    "otp",
    "recovery",
    "credential",
    "credentials",
    "hash",
    "iban",
    "cookie",
    "pin",
    "private",
    "apikey",
    "session",
];

/// A last segment that makes the field a setting ABOUT a credential (a length, a duration, a
/// policy, a count, a flag), e.g. `security.password_min_length`, not the credential itself.
const POLICY_SUFFIXES: [&str; 8] = [
    "length", "minutes", "hours", "days", "policy", "required", "attempts", "enabled",
];

/// True if a field with this name must never have its value audited.
pub fn is_denied_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    if lower.contains("api_key") {
        return true;
    }
    let segments: Vec<&str> = lower.split(['_', '.', '-']).collect();
    let is_policy = segments
        .last()
        .is_some_and(|last| POLICY_SUFFIXES.contains(last));
    !is_policy
        && segments
            .iter()
            .any(|segment| DENIED_SEGMENTS.contains(segment))
}

/// The before/after pair as stored: changed fields only, deny-listed values masked.
/// `None` stays `None`; a value that is not a JSON object is a programming error (`Err`).
pub fn prepare(
    before: Option<Value>,
    after: Option<Value>,
) -> Result<(Option<Value>, Option<Value>), NotAnObject> {
    let before = before.map(into_object).transpose()?;
    let after = after.map(into_object).transpose()?;
    let (before, after) = match (before, after) {
        (Some(mut before), Some(mut after)) => {
            let unchanged: Vec<String> = before
                .iter()
                .filter(|(key, value)| after.get(*key) == Some(*value))
                .map(|(key, _)| key.clone())
                .collect();
            for key in &unchanged {
                before.remove(key);
                after.remove(key);
            }
            (Some(before), Some(after))
        }
        other => other,
    };
    Ok((
        before.map(|object| mask(object, REDACTED)),
        after.map(|object| mask(object, CHANGED)),
    ))
}

/// `before`/`after` must be JSON objects (audit_events CHECK `jsonb_typeof = 'object'`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotAnObject;

fn into_object(value: Value) -> Result<Map<String, Value>, NotAnObject> {
    match value {
        Value::Object(object) => Ok(object),
        _ => Err(NotAnObject),
    }
}

fn mask(object: Map<String, Value>, marker: &str) -> Value {
    Value::Object(
        object
            .into_iter()
            .map(|(key, value)| {
                let value = if is_denied_key(&key) {
                    Value::String(marker.to_owned())
                } else {
                    mask_nested(value, marker)
                };
                (key, value)
            })
            .collect(),
    )
}

fn mask_nested(value: Value, marker: &str) -> Value {
    match value {
        Value::Object(object) => mask(object, marker),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| mask_nested(item, marker))
                .collect(),
        ),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn credential_keys_are_denied_on_any_segment() {
        for denied in [
            "password",
            "password_hash",
            "new_password",
            "totp_secret",
            "recovery_codes",
            "mfa.otp",
            "access-token",
            "refresh_token",
            "api_key",
            "x_api_key",
            "payroll_iban",
            "payroll_iban_last4",
            "client_credentials",
            "session_id",
            "PIN",
            "Password",
        ] {
            assert!(is_denied_key(denied), "{denied} must be denied");
        }
        for kept in [
            "key",
            "value",
            "name_ar",
            "status",
            "shipping",
            "spinner",
            "tokenize_later_card",
            "hashtag",
            "general.timezone",
            "security.password_min_length",
            "security.session_idle_minutes",
            "security.mfa_policy",
        ] {
            assert!(!is_denied_key(kept), "{kept} must be kept");
        }
    }

    #[test]
    fn keeps_only_changed_fields_and_masks_secrets() {
        let before =
            json!({"name": "A", "status": "active", "password_hash": "x1", "same_secret": "s"});
        let after = json!({"name": "B", "status": "active", "password_hash": "x2", "same_secret": "s", "new": 1});
        let (before, after) = prepare(Some(before), Some(after)).unwrap();
        assert_eq!(
            before,
            Some(json!({"name": "A", "password_hash": REDACTED}))
        );
        assert_eq!(
            after,
            Some(json!({"name": "B", "password_hash": CHANGED, "new": 1}))
        );
    }

    #[test]
    fn masks_nested_and_create_only_events() {
        let after = json!({"connector": {"api_key": "k", "label": "L"}, "items": [{"token": "t"}]});
        let (before, after) = prepare(None, Some(after)).unwrap();
        assert_eq!(before, None);
        assert_eq!(
            after,
            Some(
                json!({"connector": {"api_key": CHANGED, "label": "L"}, "items": [{"token": CHANGED}]})
            )
        );
    }

    #[test]
    fn no_value_of_a_denied_key_survives() {
        let secret = "SYNTHETIC-SECRET-VALUE";
        let before = json!({"secret": secret, "nested": {"otp": secret}, "list": [{"recovery_code": secret}]});
        let after = json!({"secret": "other", "nested": {"otp": "other"}, "list": [{"recovery_code": "other"}]});
        let (before, after) = prepare(Some(before), Some(after)).unwrap();
        let stored = format!("{before:?}{after:?}");
        assert!(!stored.contains(secret), "{stored}");
        assert!(!stored.contains("other"), "{stored}");
    }

    #[test]
    fn rejects_non_objects() {
        assert_eq!(prepare(Some(json!([1])), None), Err(NotAnObject));
        assert_eq!(prepare(None, Some(json!("x"))), Err(NotAnObject));
    }
}
