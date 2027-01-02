//! An allowance that a month worked in part does not pay (T-0280, q999-9). Synthetic data only.
#![allow(dead_code)]

use access::Caller;
use audit::RequestMeta;
use kernel::{CivilDate, Money};
use payroll::Payroll;
use payroll::components::PayComponentInput;
use payroll::item_settings::{self, PayItemSettingInput};
use payroll::pay_items::{PayItemCalculation, PayItemKind};
use serde_json::json;
use uuid::Uuid;

/// `person` has transport of 600.00 a month from `from` on, paid by IF(WORKING_DAYS < DAYS_IN_MONTH, 0, FIXED_AMOUNT).
pub async fn transport_only_in_a_full_month(
    module: &Payroll,
    by: &Caller<'_>,
    person: Uuid,
    from: CivilDate,
) {
    let meta = RequestMeta::default();
    let input = PayComponentInput {
        code: None,
        name_ar: "بدل نقل".into(),
        name_en: None,
        amount: Money::from_halalas(60_000),
        effective_from: from,
        effective_to: None,
    };
    let made = payroll::components::create(module, by, &meta, person, &input)
        .await
        .unwrap();
    let item = (PayItemKind::Allowance, made.code.as_str());
    let now = item_settings::get(module, by, item.0, item.1, None)
        .await
        .unwrap();
    let variable = |key: &str| json!({"type": "VARIABLE", "key": key});
    let formula = json!([
        {"type": "FUNCTION", "name": "IF"},
        {"type": "OPEN"},
        variable("WORKING_DAYS"),
        {"type": "OPERATOR", "name": "LESS"},
        variable("DAYS_IN_MONTH"),
        {"type": "COMMA"},
        {"type": "NUMBER", "value": "0"},
        {"type": "COMMA"},
        variable("FIXED_AMOUNT"),
        {"type": "CLOSE"}
    ]);
    let input = PayItemSettingInput {
        expected_version: now.version,
        enabled: Some(Some(true)),
        payment_way: None,
        default_payment_way: None,
        calculation: Some(PayItemCalculation::Formula),
        formula: Some(serde_json::from_value(formula).unwrap()),
    };
    item_settings::set(module, by, &meta, item, None, &input)
        .await
        .unwrap();
}
