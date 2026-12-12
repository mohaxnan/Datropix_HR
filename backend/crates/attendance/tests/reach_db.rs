//! T-0145: a grant reach (SELF / TEAM / ASSIGNED) really limits the rows an EXISTING attendance
//! endpoint returns (spec 06 §10 check 2), and a role change takes effect on the next request.
//! The role is built through the real editor and assignment services. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::Arc;

use access::editor::{Editor, RoleCreateInput, RoleGrantsInput};
use access::roles::{RoleAssignmentInput, RoleGrant};
use access::testing::{CollectingLog, member, member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, GrantReach, Principal, Registry, RoleAccess, ScopeKind};
use attendance::shifts::{AssignmentFilter, ShiftAssignmentInput, ShiftInput};
use attendance::{AbsenceCalendar, Attendance, CalendarFuture, LeaveSpan};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{CivilDate, FakeClock, PageRequest};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    attendance::PERMISSIONS,
]);

struct NoAbsences;

impl AbsenceCalendar for NoAbsences {
    fn holidays<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, BTreeSet<NaiveDate>> {
        Box::pin(async { Ok(BTreeSet::new()) })
    }

    fn approved_leave<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _employees: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<LeaveSpan>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

async fn summary_ids(module: &Attendance, who: &Principal) -> Vec<Uuid> {
    let page = PageRequest::new(None, None).unwrap();
    let mut ids: Vec<Uuid> =
        attendance::report::monthly_summary(module, &caller(who), "2026-11", &page)
            .await
            .unwrap()
            .items
            .iter()
            .map(|item| item.employee_id)
            .collect();
    ids.sort();
    ids
}

/// Replaces the role's only grant (`time.attendance.read`) with `reach`; returns the new version.
async fn set_reach(editor: Editor<'_>, role_code: &str, version: i32, reach: GrantReach) -> i32 {
    let input = RoleGrantsInput {
        grants: vec![RoleGrant {
            code: "time.attendance.read".into(),
            reach,
        }],
        expected_version: version,
        reason: None,
    };
    access::editor::replace_grants(editor, role_code, &input)
        .await
        .unwrap()
        .role
        .version
}

fn sorted(mut ids: Vec<Uuid>) -> Vec<Uuid> {
    ids.sort();
    ids
}

#[tokio::test]
async fn a_team_reach_on_an_entity_assignment_limits_the_rows_to_own_reports_in_the_entity() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let supervisor = member(db.migrator(), db.app_user(), tenant, &[]).await;

    // Two legal entities; the supervisor (Jeddah) manages one report in Jeddah and one in Riyadh;
    // a third Jeddah employee is not his report.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity = |name: &'static str| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', $2) RETURNING id",
        )
        .bind(t)
        .bind(name)
    };
    let jeddah = entity("Synthetic Jeddah")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let riyadh = entity("Synthetic Riyadh")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let employee = |code: &'static str, legal_entity: Uuid| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(legal_entity)
    };
    let boss = employee("SUP", jeddah).fetch_one(&mut *tx).await.unwrap();
    let report_jeddah = employee("RJ", jeddah).fetch_one(&mut *tx).await.unwrap();
    let report_riyadh = employee("RR", riyadh).fetch_one(&mut *tx).await.unwrap();
    let stranger = employee("SJ", jeddah).fetch_one(&mut *tx).await.unwrap();
    people::directory::seed_user_link(&mut tx, boss, supervisor.membership_id)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id = ANY($3)")
        .bind(t)
        .bind(boss)
        .bind(vec![report_jeddah, report_riyadh])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let module = Attendance::new(db.app_user().clone(), clock, Arc::new(NoAbsences));
    let meta = RequestMeta::default();
    let shift = attendance::shifts::create(
        &module,
        &caller(&owner),
        &meta,
        &ShiftInput {
            code: "DAY".into(),
            name_ar: "وردية".into(),
            name_en: "Day shift".into(),
            start_time: "08:00".into(),
            end_time: "16:00".into(),
            grace_minutes: 0,
            work_days: vec![7, 1, 2, 3, 4],
            is_default: true,
            active: true,
        },
    )
    .await
    .unwrap();
    for id in [report_jeddah, report_riyadh, stranger] {
        attendance::shifts::create_assignment(
            &module,
            &caller(&owner),
            &meta,
            &ShiftAssignmentInput {
                shift_id: shift.id,
                employee_id: Some(id),
                org_unit_id: None,
                effective_from: CivilDate::from_naive(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()),
                effective_to: None,
            },
        )
        .await
        .unwrap();
    }

    // The owner builds the role through the editor: time.attendance.read at TEAM.
    let log = CollectingLog::default();
    let owner_caller = caller(&owner);
    let editor = Editor {
        database: db.app_user(),
        caller: &owner_caller,
        log: &log,
        registry: &REGISTRY,
    };
    let role = access::editor::create_role(
        editor,
        &RoleCreateInput {
            name_ar: "مشرف فرع".into(),
            name_en: "Branch supervisor".into(),
            description_ar: None,
            description_en: None,
            copy_from_role_code: None,
            template: None,
        },
    )
    .await
    .unwrap();
    let mut version = role.version;
    version = set_reach(editor, &role.code, version, GrantReach::Team).await;
    access::roles::assign_role(
        db.app_user(),
        &owner_caller,
        &log,
        supervisor.membership_id,
        &RoleAssignmentInput {
            role_code: role.code.clone(),
            scope: ScopeKind::LegalEntity,
            legal_entity_id: Some(jeddah),
            org_unit_id: None,
        },
    )
    .await
    .unwrap();

    // TEAM × Jeddah = his own reports who are in Jeddah: one row.
    assert_eq!(summary_ids(&module, &supervisor).await, vec![report_jeddah]);
    let listed = attendance::shifts::list_assignments(
        &module,
        &caller(&supervisor),
        AssignmentFilter {
            employee_id: None,
            org_unit_id: None,
            shift_id: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        listed
            .items
            .iter()
            .filter_map(|a| a.employee_id)
            .collect::<Vec<_>>(),
        vec![report_jeddah],
        "shift assignments of people outside the reach are hidden"
    );
    // A direct request for a covered vs an uncovered employee.
    let one = |employee_id| AssignmentFilter {
        employee_id: Some(employee_id),
        org_unit_id: None,
        shift_id: None,
    };
    let hidden = attendance::shifts::list_assignments(&module, &caller(&supervisor), one(stranger))
        .await
        .unwrap();
    assert!(hidden.items.is_empty());

    // The change takes effect on the next request: ASSIGNED = everyone in Jeddah.
    version = set_reach(editor, &role.code, version, GrantReach::Assigned).await;
    assert_eq!(
        summary_ids(&module, &supervisor).await,
        sorted(vec![boss, report_jeddah, stranger])
    );
    // SELF = only himself (he is in Jeddah).
    set_reach(editor, &role.code, version, GrantReach::OwnSelf).await;
    assert_eq!(summary_ids(&module, &supervisor).await, vec![boss]);
    // The owner (company-wide, unchanged default role) still sees all four.
    assert_eq!(
        summary_ids(&module, &owner).await,
        sorted(vec![boss, report_jeddah, report_riyadh, stranger])
    );
}
