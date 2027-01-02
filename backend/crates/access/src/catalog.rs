//! Editor metadata of every permission code (spec 06 §8.2–§8.3, T-0145): its tree group, whether a
//! grant of it takes a reach (`scoped`), whether it is sensitive, the codes it needs, and the starter
//! templates of a new role.
//!
//! The metadata lives here, not on [`crate::PermissionDef`], so the module crates need no change.
//!
//! `scoped = true` ONLY for codes whose module checks the permission per person (through
//! `require_for` / `require_on_employee` / `Grants::covers` / `people::insights::scope_of`), so a
//! SELF or TEAM reach really limits the rows (verified per module in the T-0145 card). A code whose
//! every endpoint needs a company-wide grant (`Caller::require`) is NOT scoped: the editor refuses
//! SELF / TEAM for it (400 NOT_SCOPED) instead of storing a reach nobody enforces. Those codes are
//! listed in the card (people.employee.*, payroll.*, eos.settlement.*, time.shift.manage).
//!
//! A code missing from [`METADATA`] (a module added it later) is treated as not scoped and
//! sensitive: the safe default until its row is added.

use crate::GrantReach;

/// Editor metadata of one permission code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionMeta {
    pub code: &'static str,
    /// The grant takes a reach (SELF / TEAM / ASSIGNED); otherwise only ASSIGNED.
    pub scoped: bool,
    pub sensitive: bool,
    /// Codes this one needs to be useful (shown, not enforced).
    pub requires: &'static [&'static str],
}

const fn m(
    code: &'static str,
    scoped: bool,
    sensitive: bool,
    requires: &'static [&'static str],
) -> PermissionMeta {
    PermissionMeta {
        code,
        scoped,
        sensitive,
        requires,
    }
}

/// Every known code (spec 06 §8.3 table, `scoped` narrowed to what the modules enforce).
pub const METADATA: &[PermissionMeta] = &[
    m("people.employee.read", false, false, &[]),
    m(
        "people.employee.write",
        false,
        true,
        &["people.employee.read"],
    ),
    // T-0200: home, emergency and family data, apart from the file itself.
    m(
        "people.personal.read",
        false,
        true,
        &["people.employee.read"],
    ),
    m(
        "people.personal.write",
        false,
        true,
        &["people.personal.read"],
    ),
    // T-0116 s788-1: a whole account number, one at a time, audited; company-wide only.
    m(
        "people.payroll_details.reveal",
        false,
        true,
        &["people.employee.read"],
    ),
    m("time.attendance.read", true, false, &[]),
    m("time.punch.manage", true, false, &["time.attendance.read"]),
    m("time.shift.manage", false, false, &["time.attendance.read"]),
    m("time.correction.submit", false, false, &[]),
    m(
        "time.correction.submit_on_behalf",
        true,
        false,
        &["time.attendance.read"],
    ),
    // T-0144: checked per person (`Grants::covers` / `require_on_employee`; an org-unit change
    // needs a company-wide grant).
    m("time.roster.read", true, false, &[]),
    m("time.roster.assign", true, false, &["time.roster.read"]),
    m("time.roster.publish", true, true, &["time.roster.read"]),
    m(
        "time.roster.change_past",
        true,
        true,
        &["time.roster.assign"],
    ),
    m(
        "time.exemption.manage",
        true,
        true,
        &["time.attendance.read"],
    ),
    // T-0149: review and manage are checked per person; a confirmation covers a whole legal entity.
    m("time.sheet.review", true, false, &["time.attendance.read"]),
    m("time.sheet.manage", true, true, &["time.attendance.read"]),
    m("time.sheet.confirm", false, true, &["time.sheet.manage"]),
    // T-0242 slice 2: one's own punch only (no reach); the kept coordinates of a punch are read per person.
    m("time.punch.self", false, false, &[]),
    m(
        "time.punch_position.read",
        true,
        true,
        &["time.attendance.read"],
    ),
    // T-0242 slice 3: the bound phones of people in reach (list, release) and the binding mode.
    m("time.device.manage", true, true, &["time.attendance.read"]),
    m("leave.request.read", true, false, &[]),
    m("leave.request.submit", false, false, &[]),
    m(
        "leave.request.submit_on_behalf",
        true,
        false,
        &["leave.request.read"],
    ),
    // T-0254 S1: a start date outside the request window, checked per employee.
    m(
        "leave.request.outside_window",
        true,
        false,
        &["leave.request.submit_on_behalf"],
    ),
    m("leave.type.manage", false, true, &["leave.request.read"]),
    // T-0208: the paper can be a medical one; checked per employee.
    m("leave.paper.open", true, true, &["leave.request.read"]),
    m("payroll.run.read", false, true, &[]),
    m("payroll.run.manage", false, true, &["payroll.run.read"]),
    // T-0244 S3: the amounts in the run table, apart from preparing and sending the run.
    m(
        "payroll.run.edit_amounts",
        false,
        true,
        &["payroll.run.read"],
    ),
    m("payroll.run.lock", false, true, &["payroll.run.read"]),
    // T-0244 S2: reopening a locked run; no default role holds it.
    m("payroll.run.reopen", false, true, &["payroll.run.read"]),
    m("payroll.run.export", false, true, &["payroll.run.read"]),
    // T-0280 S3m-3: what was paid by hand outside a run.
    m(
        "payroll.run.pay_outside",
        false,
        true,
        &["payroll.run.read"],
    ),
    m(
        "payroll.component.manage",
        false,
        true,
        &["payroll.run.read"],
    ),
    m("payroll.payslip.read_own", false, false, &[]),
    // T-0270: business trips, with the reaches of the loans.
    m("payroll.trip.read", true, false, &[]),
    m("payroll.trip.request", false, false, &[]),
    m(
        "payroll.trip.request_on_behalf",
        true,
        false,
        &["payroll.trip.read"],
    ),
    m("payroll.trip.manage", true, true, &["payroll.trip.read"]),
    // T-0297: flight tickets, with the reaches of the trips.
    m("payroll.ticket.read", true, false, &[]),
    m("payroll.ticket.request", false, false, &[]),
    m(
        "payroll.ticket.request_on_behalf",
        true,
        false,
        &["payroll.ticket.read"],
    ),
    m(
        "payroll.ticket.manage",
        true,
        true,
        &["payroll.ticket.read"],
    ),
    m("loans.loan.read", true, false, &[]),
    m("loans.loan.request", false, false, &[]),
    m(
        "loans.loan.request_on_behalf",
        true,
        false,
        &["loans.loan.read"],
    ),
    m("loans.loan.manage", true, true, &["loans.loan.read"]),
    // T-0163 (s392-1): checked per employee (`require_on_employee`); never on one's own loan.
    m("loans.loan.disburse", true, true, &["loans.loan.read"]),
    // T-0279 S4: per employee as well, never on one's own loan.
    m("loans.loan.forgive", true, true, &["loans.loan.read"]),
    m("eos.settlement.read", false, true, &[]),
    m(
        "eos.settlement.manage",
        false,
        true,
        &["eos.settlement.read"],
    ),
    m(
        "eos.settlement.export",
        false,
        true,
        &["eos.settlement.read"],
    ),
    m("eos.rule.manage", false, true, &["eos.settlement.read"]),
    // T-0152: exit cases, company-wide (`Caller::require`).
    m("eos.exit.read", false, true, &[]),
    m("eos.exit.manage", false, true, &["eos.exit.read"]),
    m("custody.asset.read", false, false, &[]),
    m(
        "custody.asset.manage",
        false,
        false,
        &["custody.asset.read"],
    ),
    m(
        "custody.assignment.read",
        true,
        false,
        &["custody.asset.read"],
    ),
    m(
        "custody.assignment.manage",
        true,
        false,
        &["custody.assignment.read"],
    ),
    m("custody.request.submit", false, false, &[]),
    m(
        "custody.damage.manage",
        true,
        true,
        &["custody.assignment.read"],
    ),
    m("discipline.violation.read", true, false, &[]),
    m(
        "discipline.violation.record",
        true,
        true,
        &["discipline.violation.read"],
    ),
    m(
        "discipline.violation.exempt",
        true,
        true,
        &["discipline.violation.read"],
    ),
    m("discipline.violation.report", true, false, &[]),
    m(
        "discipline.rule.manage",
        false,
        true,
        &["discipline.violation.read"],
    ),
    m("letters.letter.read", true, false, &[]),
    m("letters.letter.request", false, false, &[]),
    m(
        "letters.letter.request_on_behalf",
        true,
        false,
        &["letters.letter.read"],
    ),
    m(
        "letters.letter.revoke",
        true,
        false,
        &["letters.letter.read"],
    ),
    m("letters.template.read", false, false, &[]),
    m(
        "letters.template.manage",
        false,
        false,
        &["letters.template.read"],
    ),
    m("approvals.type.read", false, false, &[]),
    m(
        "approvals.type.manage",
        false,
        true,
        &["approvals.type.read"],
    ),
    m(
        "approvals.request.submit",
        false,
        false,
        &["approvals.type.read"],
    ),
    m(
        "approvals.request.submit_on_behalf",
        true,
        false,
        &["approvals.type.read"],
    ),
    m(
        "approvals.request.read",
        true,
        false,
        &["approvals.type.read"],
    ),
    m(
        "approvals.request.cancel_any",
        true,
        false,
        &["approvals.request.read"],
    ),
    // T-0206: checked per subject; decides in another person's name.
    m(
        "approvals.request.act_for",
        true,
        true,
        &["approvals.request.read"],
    ),
    m(
        "approvals.delegation.manage_own",
        false,
        false,
        &["approvals.type.read"],
    ),
    m(
        "approvals.delegation.manage",
        false,
        true,
        &["approvals.type.read"],
    ),
    m(
        "reports.headcount.read",
        true,
        false,
        &["people.employee.read"],
    ),
    m(
        "reports.attendance.read",
        true,
        false,
        &["time.attendance.read"],
    ),
    m("reports.leave.read", true, false, &["leave.request.read"]),
    m("reports.payroll.read", true, true, &["payroll.run.read"]),
    m(
        "reports.documents.read",
        true,
        false,
        &["people.employee.read"],
    ),
    m("reports.eos.read", true, true, &["eos.settlement.read"]),
    m("reports.loans.read", true, false, &["loans.loan.read"]),
    m(
        "reports.discipline.read",
        true,
        false,
        &["discipline.violation.read"],
    ),
    m("today.board.read", true, false, &[]),
    m("alerts.hr_alert.receive", true, false, &[]),
    m("alerts.notification.read_own", false, false, &[]),
    m("selfservice.summary.read", false, false, &[]),
    m("platform.company.read", false, false, &[]),
    m(
        "platform.company.update",
        false,
        true,
        &["platform.company.read"],
    ),
    m("platform.settings.read", false, false, &[]),
    m(
        "platform.settings.update",
        false,
        true,
        &["platform.settings.read"],
    ),
    m("platform.role.read", false, false, &[]),
    m(
        "platform.role.assign",
        false,
        true,
        &["platform.role.read", "platform.user.read"],
    ),
    m("platform.role.manage", false, true, &["platform.role.read"]),
    m("platform.user.read", false, false, &[]),
    m("platform.audit.read", false, true, &[]),
    // T-0148 tasks: read / create_any / manage / close_unproven are checked per subject employee.
    m("tasks.task.read", true, false, &[]),
    m("tasks.task.create", false, false, &[]),
    m("tasks.task.create_any", true, false, &["tasks.task.create"]),
    m("tasks.task.manage", true, false, &["tasks.task.read"]),
    m(
        "tasks.task.close_unproven",
        true,
        true,
        &["tasks.task.read"],
    ),
    m("tasks.template.manage", false, false, &[]),
    m("tasks.rule.manage", false, false, &[]),
    // T-0242 S4: legal holds on kept personal data, company-wide (`Caller::require`).
    m("privacy.hold.manage", false, true, &[]),
];

/// The metadata of `code`; unknown codes get the safe default (not scoped, sensitive).
pub fn meta(code: &str) -> PermissionMeta {
    METADATA
        .iter()
        .find(|meta| meta.code == code)
        .copied()
        .unwrap_or(PermissionMeta {
            code: "",
            scoped: false,
            sensitive: true,
            requires: &[],
        })
}

/// Tree group of the roles screen: the module, except `alerts.*` which joins `today`.
pub fn group(code: &str) -> &str {
    let module = code.split('.').next().unwrap_or(code);
    if module == "alerts" { "today" } else { module }
}

/// Whether `reach` may be stored for `code`.
pub fn accepts(code: &str, reach: GrantReach) -> bool {
    reach == GrantReach::Assigned || meta(code).scoped
}

/// Starter templates of a new role (spec 06 §3, §8.3). Every grant at ASSIGNED.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RoleTemplate {
    /// Every `*.read` code and every report; no write, no export.
    ReadOnly,
    BranchSupervisor,
    /// `time.*` except managing shift templates and confirming the monthly sheet, plus the
    /// attendance report.
    AttendanceOfficer,
    /// Payroll maker: prepare and calculate, no lock, no bank file.
    PayrollMaker,
}

impl RoleTemplate {
    /// The template's codes among `registered` (codes not registered are skipped).
    pub fn codes<'a>(self, registered: impl Iterator<Item = &'a str>) -> Vec<String> {
        let mut codes: Vec<String> = registered
            .filter(|code| self.includes(code))
            .map(str::to_owned)
            .collect();
        codes.sort_unstable();
        codes.dedup();
        codes
    }

    fn includes(self, code: &str) -> bool {
        match self {
            // Private data of employees and their families is given by hand (T-0200).
            // The kept coordinates of punches too (T-0242): HR admin only, given by hand.
            RoleTemplate::ReadOnly => {
                (code.ends_with(".read") || code.starts_with("reports."))
                    && code != "people.personal.read"
                    && code != "time.punch_position.read"
            }
            RoleTemplate::BranchSupervisor => matches!(
                code,
                "people.employee.read"
                    | "time.attendance.read"
                    | "time.punch.manage"
                    | "leave.request.read"
                    | "discipline.violation.read"
                    | "approvals.request.read"
                    | "approvals.type.read"
            ),
            RoleTemplate::AttendanceOfficer => {
                (code.starts_with("time.")
                    && code != "time.shift.manage"
                    && code != "time.sheet.confirm"
                    && code != "time.punch_position.read")
                    || code == "reports.attendance.read"
            }
            RoleTemplate::PayrollMaker => matches!(
                code,
                "payroll.run.read"
                    | "payroll.run.manage"
                    | "payroll.run.edit_amounts"
                    | "payroll.run.pay_outside"
                    | "payroll.component.manage"
                    | "reports.payroll.read"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_is_unique_and_well_formed() {
        let mut codes: Vec<&str> = METADATA.iter().map(|meta| meta.code).collect();
        codes.sort_unstable();
        let before = codes.len();
        codes.dedup();
        assert_eq!(codes.len(), before, "a code is listed twice");
        for meta in METADATA {
            assert!(crate::is_permission_code(meta.code), "{}", meta.code);
            for required in meta.requires {
                assert!(
                    METADATA.iter().any(|other| other.code == *required),
                    "{} requires unknown {required}",
                    meta.code
                );
            }
        }
    }

    #[test]
    fn flat_codes_take_only_assigned_and_unknown_codes_are_safe() {
        assert!(accepts("time.attendance.read", GrantReach::Team));
        assert!(!accepts("payroll.run.lock", GrantReach::Team));
        assert!(!accepts("people.employee.read", GrantReach::OwnSelf));
        assert!(accepts("payroll.run.lock", GrantReach::Assigned));
        let unknown = meta("later.thing.read");
        assert!(!unknown.scoped && unknown.sensitive);
        assert_eq!(group("alerts.hr_alert.receive"), "today");
        assert_eq!(group("payroll.run.read"), "payroll");
    }

    /// T-0163 (s392-1): the payout right can be held for a team (the module checks it per
    /// employee); it stays sensitive and needs read on loans.
    #[test]
    fn loan_payout_right_takes_a_reach() {
        assert!(accepts("loans.loan.disburse", GrantReach::Team));
        let payout = meta("loans.loan.disburse");
        assert!(payout.sensitive);
        assert_eq!(payout.requires, &["loans.loan.read"]);
    }

    #[test]
    fn templates_follow_the_spec() {
        let all: Vec<&str> = METADATA.iter().map(|meta| meta.code).collect();
        let read_only = RoleTemplate::ReadOnly.codes(all.iter().copied());
        assert!(read_only.contains(&"payroll.run.read".to_owned()));
        assert!(read_only.contains(&"reports.payroll.read".to_owned()));
        assert!(!read_only.contains(&"people.personal.read".to_owned()));
        assert!(read_only.iter().all(|code| !code.ends_with(".manage")
            && !code.ends_with(".write")
            && code != "payroll.run.export"));
        let maker = RoleTemplate::PayrollMaker.codes(all.iter().copied());
        // T-0244 S3: a payroll maker keeps changing the amounts of his runs.
        assert!(maker.contains(&"payroll.run.edit_amounts".to_owned()));
        // As the roles that existed at 0148: who prepares a run records what was paid by hand outside it.
        assert!(maker.contains(&"payroll.run.pay_outside".to_owned()));
        assert!(!maker.contains(&"payroll.run.lock".to_owned()));
        assert!(!maker.contains(&"payroll.run.reopen".to_owned()));
        assert!(!maker.contains(&"payroll.run.export".to_owned()));
        let attendance = RoleTemplate::AttendanceOfficer.codes(all.iter().copied());
        assert!(attendance.contains(&"time.punch.manage".to_owned()));
        assert!(!attendance.contains(&"time.shift.manage".to_owned()));
        // T-0149: whoever prepares the monthly sheet does not confirm it.
        assert!(attendance.contains(&"time.sheet.manage".to_owned()));
        assert!(!attendance.contains(&"time.sheet.confirm".to_owned()));
        assert_eq!(
            RoleTemplate::BranchSupervisor
                .codes(all.iter().copied())
                .len(),
            7
        );
    }
}
