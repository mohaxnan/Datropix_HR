//! T-0160: every built-in request type the api wires is classified in `approvals::money`, the money
//! ones are exactly payroll, loans and end of service, and no default path lets the clock approve
//! money. A new module's type that is not classified fails here (and in `ensure_builtin_type`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use approvals::config::BuiltinType;

fn all_builtin_types() -> Vec<BuiltinType> {
    vec![
        leave::approval_type(),
        // T-0153: cancel, shorten or extend an approved leave, or confirm the return from it.
        leave::changes::approval_type(),
        loans::approval_type(),
        // T-0154: postpone / reschedule / early settlement of a loan.
        loans::change_approval_type(),
        payroll::approval_type(),
        payroll::trips::approval_type(),
        payroll::tickets::approval_type(),
        eos::approval_type(),
        letters::approval_type(),
        attendance::approval_type(),
        attendance::short_absence::approval_type(),
        attendance::overtime_request::approval_type(),
        // T-0242 S3: a new phone for self check-in.
        attendance::devices::binding_type(),
        // T-0244 S6: a monthly attendance sheet sent for review.
        attendance::sheet::review_type(),
        discipline::approval_type(),
        // T-0299: what a manager reported.
        discipline::reports::approval_type(),
        custody::approval_type(),
        // T-0257 S1: the employee's own resignation (switched on by the company; no default chain).
        eos::resignations::resignation_type(),
    ]
}

#[test]
fn every_builtin_type_is_classified_and_money_types_never_auto_approve() {
    let types = all_builtin_types();
    let mut money = Vec::new();
    for builtin in &types {
        assert!(
            approvals::money::is_classified_builtin(builtin.code),
            "{} is not classified in approvals::money",
            builtin.code
        );
        if approvals::money::is_money_type(builtin.code, Some(builtin.module)) {
            money.push(builtin.code);
        }
        let path = &builtin.default_steps;
        let checked = approvals::money::check_steps(builtin.code, Some(builtin.module), path);
        assert!(checked.is_ok(), "{} default path", builtin.code);
    }
    money.sort_unstable();
    assert_eq!(
        money,
        [
            "business_trip",
            "eos_settlement",
            "flight_ticket",
            "loan",
            "loan_change",
            "payroll_run"
        ]
    );
    // Every classified code is a real built-in type (no stale entry).
    let codes: Vec<&str> = types.iter().map(|t| t.code).collect();
    for code in approvals::kinds::codes() {
        assert!(codes.contains(code), "{code} listed but not wired");
    }
}
