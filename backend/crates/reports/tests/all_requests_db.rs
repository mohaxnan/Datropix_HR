//! T-0206: the list of all requests through the real people directory on PostgreSQL (TestDb, RLS). A
//! reader learns of a request only when he may open it: not by the rows, the total, the search or the
//! Excel file. And the reminder and the paper of one request. Synthetic data only.
//!
//! Two legal entities. ALI (first) reports to MIDDLE, who has no user, who reports to TOP. BASMA
//! (second) reports to TOP.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::io::Read;
use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::Approvals;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::{ChainInput, RequestTypeInput, SubmitMode};
use approvals::delegations::DelegationInput;
use approvals::overview::{self, OverviewFilter, RequestOverviewPage};
use approvals::requests::{
    self, ActedAs, ApprovalRequest, Decision, DecisionInput, HistoryEvent, RequestStatus,
    SubmitInput,
};
use approvals::stand_in::{self, ApproveNext, DecideForInput, HandOverInput};
use audit::RequestMeta;
use chrono::{TimeDelta, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use payroll::payslip_pdf::PayslipLanguage;
use people::directory::PeopleDirectory;
use serde_json::{Value, json};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    payroll::PERMISSIONS,
    loans::PERMISSIONS,
    alerts::PERMISSIONS,
]);
static ACCESS: RoleAccess = RoleAccess;

struct World {
    db: TestDb,
    tenant: TenantContext,
    clock: Arc<FakeClock>,
    admin: Principal,
    owner: Principal,
    /// HR of the whole company, of the first entity, of his own team.
    hr_all: Principal,
    hr_first: Principal,
    top: Principal,
    ali: Principal,
    basma: Principal,
}

fn caller(principal: Principal) -> Caller<'static> {
    Caller {
        principal,
        access: &ACCESS,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

fn page(limit: u32, cursor: Option<String>) -> PageRequest {
    PageRequest::new(Some(limit), cursor).unwrap()
}

impl World {
    async fn new() -> World {
        let db = TestDb::create().await;
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let role = |role| member_with_role(db.migrator(), db.app_user(), tenant, role);
        let (admin, owner) = (
            role(DefaultRole::HrAdmin).await,
            role(DefaultRole::Owner).await,
        );
        let (ali, basma) = (
            role(DefaultRole::Employee).await,
            role(DefaultRole::Employee).await,
        );
        let hr_all = member(
            db.migrator(),
            db.app_user(),
            tenant,
            &[("hr_officer", DataScope::All)],
        )
        .await;
        let first = legal_entity(&db, tenant).await;
        let second = legal_entity(&db, tenant).await;
        let hr_first = member(
            db.migrator(),
            db.app_user(),
            tenant,
            &[("hr_officer", DataScope::LegalEntity(first))],
        )
        .await;
        let top = member(
            db.migrator(),
            db.app_user(),
            tenant,
            &[("hr_officer", DataScope::Team)],
        )
        .await;
        let top_employee = employee(&db, tenant, first, "TOP", "خالد", None, Some(top)).await;
        let middle = employee(
            &db,
            tenant,
            first,
            "MIDDLE",
            "ماجد",
            Some(top_employee),
            None,
        )
        .await;
        employee(&db, tenant, first, "ALI", "علي", Some(middle), Some(ali)).await;
        employee(
            &db,
            tenant,
            second,
            "BASMA",
            "بسمة",
            Some(top_employee),
            Some(basma),
        )
        .await;
        let world = World {
            db,
            tenant,
            clock: Arc::new(FakeClock::new(Utc::now())),
            admin,
            owner,
            hr_all,
            hr_first,
            top,
            ali,
            basma,
        };
        let two_steps = vec![person_step(world.owner), role_step("hr_admin")];
        world.request_type("leave", "leave", two_steps).await;
        world
            .request_type("payroll_run", "payroll", vec![role_step("owner")])
            .await;
        world
            .request_type("loan", "loans", vec![role_step("owner")])
            .await;
        world
    }

    fn engine(&self) -> Approvals {
        Approvals::new(
            self.db.app_user().clone(),
            Arc::new(PeopleDirectory),
            self.clock.clone(),
        )
    }

    async fn request_type(&self, code: &str, module: &str, steps: Vec<StepSpec>) {
        let engine = self.engine();
        let admin = caller(self.admin);
        let created = approvals::config::create_type(
            &engine,
            &admin,
            &meta(),
            &RequestTypeInput {
                code: Some(code.into()),
                name_ar: format!("نوع {code}"),
                name_en: format!("Type {code}"),
                module: Some(module.into()),
                enabled: Some(true),
                submit_mode: Some(SubmitMode::Both),
                ..RequestTypeInput::default()
            },
        )
        .await
        .unwrap();
        approvals::config::create_chain(
            &engine,
            &admin,
            &meta(),
            created.id,
            &ChainInput {
                after_actions: None,
                name: "Only path".into(),
                priority: 0,
                condition: None,
                steps,
                active: true,
            },
        )
        .await
        .unwrap();
    }

    /// As the owning module sends it.
    async fn send(&self, by: Principal, code: &str, facts: Value) -> Uuid {
        let mut tx = self.db.app_user().begin_tenant(&by.tenant).await.unwrap();
        let sent = requests::submit_in(
            &self.engine(),
            &mut tx,
            &caller(by),
            &meta(),
            &SubmitInput {
                request_type_code: code.into(),
                subject_ref: None,
                entity_ref: None,
                facts: Some(facts),
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        sent.id
    }

    async fn list(
        &self,
        reader: Principal,
        filter: &OverviewFilter,
    ) -> Result<RequestOverviewPage, AppError> {
        overview::list(&self.engine(), &caller(reader), filter, &page(50, None)).await
    }

    /// The ids of the list; the total must say the same.
    async fn ids(&self, reader: Principal, filter: &OverviewFilter) -> BTreeSet<Uuid> {
        let found = self.list(reader, filter).await.unwrap();
        assert_eq!(found.total, i64::try_from(found.items.len()).unwrap());
        found.items.into_iter().map(|item| item.id).collect()
    }

    async fn approve(&self, by: Principal, id: Uuid) {
        let engine = self.engine();
        let opened = requests::get(&engine, &caller(by), id).await.unwrap();
        let input = DecisionInput {
            decision: Decision::Approve,
            activation: opened.request.activation,
            comment: None,
        };
        requests::decide(&engine, &caller(by), &meta(), id, &input)
            .await
            .unwrap();
    }

    async fn remind(&self, by: Principal, id: Uuid) -> Result<i64, AppError> {
        approvals::remind::remind(&self.engine(), &caller(by), &meta(), id)
            .await
            .map(|sent| sent.recipient_count)
    }

    /// The daily scan: (requests, notices).
    async fn remind_before_limit(&self, days: u16) -> (usize, u64) {
        let mut tx = self
            .db
            .app_worker()
            .begin_tenant(&self.tenant)
            .await
            .unwrap();
        let now = self.engine().clock.now();
        let done = approvals::remind::before_limit(&mut tx, &PeopleDirectory, &[], now, days)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        (done.requests, done.notices)
    }

    /// How many reminders `who` has.
    async fn reminders_of(&self, who: Principal) -> i64 {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query_scalar(
            "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND recipient_membership_id = $2 \
               AND kind = 'APPROVAL_REMINDER'",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(who.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
    }

    /// The reminders in the history of request `id`: the step, who pressed and in what capacity.
    async fn reminder_lines(&self, id: Uuid) -> Vec<(Option<i32>, Option<Uuid>, ActedAs)> {
        requests::get(&self.engine(), &caller(self.ali), id)
            .await
            .unwrap()
            .history
            .into_iter()
            .filter(|line| line.event == HistoryEvent::Remind)
            .map(|line| (line.step, line.actor_membership_id, line.acted_as))
            .collect()
    }

    async fn hand_over(
        &self,
        by: Principal,
        id: Uuid,
        to: Principal,
    ) -> Result<ApprovalRequest, AppError> {
        let input = HandOverInput {
            to_membership_id: to.membership_id,
            activation: self.activation(id).await,
            reason: AWAY.into(),
        };
        stand_in::hand_over(&self.engine(), &caller(by), &meta(), id, &input).await
    }

    async fn approve_for(&self, by: Principal, id: Uuid) -> Result<ApprovalRequest, AppError> {
        let input = DecideForInput {
            decision: Decision::Approve,
            activation: self.activation(id).await,
            reason: AWAY.into(),
        };
        stand_in::decide_for(&self.engine(), &caller(by), &meta(), id, &input).await
    }

    async fn activation(&self, id: Uuid) -> i32 {
        let opened = requests::get(&self.engine(), &caller(self.owner), id)
            .await
            .unwrap();
        opened.request.activation
    }

    /// The `decision` of every "your step was taken over" notice of `who`, oldest first.
    async fn taken_from(&self, who: Principal) -> Vec<String> {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query_scalar(
            "SELECT params ->> 'decision' FROM notifications WHERE tenant_id = $1 \
               AND recipient_membership_id = $2 AND kind = 'APPROVAL_STEP_TAKEN' ORDER BY created_at, id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(who.membership_id)
        .fetch_all(&mut *tx)
        .await
        .unwrap()
    }

    /// (action, who did it, what was written) of the steps taken over on request `id`.
    async fn taken_over_in_the_log(&self, id: Uuid) -> Vec<(String, Uuid, Value)> {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query_as(
            "SELECT action, actor_membership_id, after_data FROM audit_events WHERE tenant_id = $1 \
               AND entity_id = $2 AND action IN ('approvals.request.hand_over', 'approvals.request.decide_for') \
             ORDER BY occurred_at, id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .unwrap()
    }

    async fn exports(&self) -> Vec<Value> {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query_scalar(
            "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'approvals.request.export' \
             ORDER BY occurred_at",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .fetch_all(&mut *tx)
        .await
        .unwrap()
    }
}

async fn legal_entity(db: &TestDb, tenant: TenantContext) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn employee(
    db: &TestDb,
    tenant: TenantContext,
    entity: Uuid,
    code: &str,
    name_ar: &str,
    manager: Option<Uuid>,
    user: Option<Principal>,
) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id, manager_id) \
         VALUES ($1, $2, $3, 'تجريبي', $2, 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $4, $5) RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(code)
    .bind(name_ar)
    .bind(entity)
    .bind(manager)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    if let Some(user) = user {
        people::directory::seed_user_link(&mut tx, id, user.membership_id)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    id
}

/// A reason somebody would type.
const AWAY: &str = "Synthetic: away this week";

/// The first field code of a refusal.
fn code_of<T>(refused: Result<T, AppError>) -> String {
    let Err(error) = refused else {
        return "accepted".to_owned();
    };
    error.details[0].code.clone()
}

fn role_step(code: &str) -> StepSpec {
    StepSpec {
        actor: StepActor::Role,
        membership_id: None,
        role_code: Some(code.into()),
        manager_level: None,
        sla_days: 0,
        on_timeout: OnTimeout::Escalate,
        if_no_actor: None,
        reassign_to_membership_id: None,
    }
}

fn person_step(person: Principal) -> StepSpec {
    StepSpec {
        actor: StepActor::Person,
        membership_id: Some(person.membership_id),
        role_code: None,
        sla_days: 2,
        ..role_step("owner")
    }
}

fn workbook_text(bytes: &[u8]) -> String {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = String::new();
    for i in 0..archive.len() {
        archive
            .by_index(i)
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
    }
    out
}

fn search(q: &str) -> OverviewFilter {
    OverviewFilter {
        q: Some(q.into()),
        ..OverviewFilter::default()
    }
}

#[tokio::test]
async fn a_reader_learns_only_of_requests_he_may_open() {
    let w = World::new().await;
    let engine = w.engine();
    let of_ali = w.send(w.ali, "leave", json!({"days": 2})).await;
    let of_basma = w.send(w.basma, "leave", json!({"days": 3})).await;
    let all = OverviewFilter::default();

    for (reader, expected) in [
        (w.hr_all, BTreeSet::from([of_ali, of_basma])),
        (w.hr_first, BTreeSet::from([of_ali])),
        // ALI's chain stops at the manager without a user: he is not in the reach of TOP.
        (w.top, BTreeSet::from([of_basma])),
    ] {
        let shown = w.ids(reader, &all).await;
        assert_eq!(shown, expected);
        // The list shows exactly what opens.
        for id in [of_ali, of_basma] {
            let opens = requests::get(&engine, &caller(reader), id).await.is_ok();
            assert_eq!(opens, shown.contains(&id));
        }
    }

    // The numbers on the chips are those of the list, and know of nothing out of reach either (T-0298).
    w.approve(w.owner, of_ali).await;
    w.approve(w.admin, of_ali).await;
    for (reader, waiting, approved) in [(w.hr_all, 1, 1), (w.hr_first, 0, 1), (w.top, 1, 0)] {
        // The chosen state does not narrow them.
        let filter = OverviewFilter {
            status: Some(RequestStatus::Approved),
            ..OverviewFilter::default()
        };
        let counts = overview::counts(&engine, &caller(reader), &filter)
            .await
            .unwrap();
        assert_eq!(counts.all, waiting + approved);
        assert_eq!((counts.in_approval, counts.approved), (waiting, approved));
        let listed = w.ids(reader, &filter).await.len();
        assert_eq!(i64::try_from(listed).unwrap(), approved);
        let found = overview::counts(&engine, &caller(reader), &search("nobody"))
            .await
            .unwrap();
        assert_eq!(found.all, 0);
    }
    let refused = overview::counts(&engine, &caller(w.ali), &all)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);

    // The search tells nothing either: a person out of reach is like a name nobody has.
    for q in ["BASMA", "بسمة", "nobody", "%"] {
        let found = w.list(w.hr_first, &search(q)).await.unwrap();
        assert_eq!((found.total, found.items.len()), (0, 0), "{q}");
    }
    for q in [" ali ", "علي", "ALI"] {
        assert_eq!(w.ids(w.hr_all, &search(q)).await, BTreeSet::from([of_ali]));
    }
    assert_eq!(
        w.ids(w.top, &search("BASMA")).await,
        BTreeSet::from([of_basma])
    );

    // Nor does the file, not even that the search found nothing more.
    let filter = search("a");
    let file = reports::all_requests::export(&engine, &caller(w.hr_first), &meta(), &filter)
        .await
        .unwrap();
    assert_eq!(file.row_count, 1);
    let text = workbook_text(&file.bytes);
    assert!(text.contains("ALI") && text.contains("علي تجريبي"));
    assert!(!text.contains("BASMA") && !text.contains("بسمة"));
    // Audited, without the searched name.
    let exports = w.exports().await;
    assert_eq!(exports.len(), 1);
    assert_eq!(exports[0]["row_count"], 1);
    assert_eq!(exports[0]["searched"], true);
    assert!(exports[0].get("q").is_none());

    // Without the right there is no list and no file; another company sees nothing of this one.
    let refused = w.list(w.ali, &all).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let refused = reports::all_requests::export(&engine, &caller(w.ali), &meta(), &all)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    assert!(w.ids(stranger, &all).await.is_empty());
    assert!(w.ids(stranger, &search("ALI")).await.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_row_says_whom_it_waits_for_and_since_when() {
    let w = World::new().await;
    let engine = w.engine();
    let id = w.send(w.ali, "leave", json!({"days": 2})).await;
    let all = OverviewFilter::default();
    let only = |page: RequestOverviewPage| {
        assert_eq!(page.items.len(), 1);
        page.items.into_iter().next().unwrap()
    };

    let first = only(w.list(w.hr_all, &all).await.unwrap());
    assert_eq!(first.id, id);
    assert_eq!(first.request_type_name_en, "Type leave");
    assert_eq!(first.subject.as_ref().unwrap().employee_code, "ALI");
    assert_eq!((first.current_step, first.step_count), (Some(1), 2));
    assert_eq!(first.assignee_membership_id, Some(w.owner.membership_id));
    assert_eq!(first.assignee_role_code, None);
    assert!(first.step_due_at.is_some() && !first.overdue);
    let since_first = first.waiting_since.unwrap();

    // The approver may decide, and whoever he delegated to for today; HR and the sender only read.
    let may_decide = |reader: Principal| {
        let engine = &engine;
        async move {
            requests::get(engine, &caller(reader), id)
                .await
                .unwrap()
                .can_decide
        }
    };
    assert!(may_decide(w.owner).await);
    for reader in [w.hr_all, w.admin, w.ali] {
        assert!(!may_decide(reader).await);
    }
    let today = CivilDate::from_naive(approvals::saudi_date(Utc::now()));
    approvals::delegations::create(
        &engine,
        &caller(w.owner),
        &meta(),
        &DelegationInput {
            from_membership_id: None,
            to_membership_id: w.hr_all.membership_id,
            request_type_id: None,
            starts_on: today,
            ends_on: today,
        },
    )
    .await
    .unwrap();
    assert!(may_decide(w.hr_all).await);

    // Past the limit of two days.
    let late = OverviewFilter {
        overdue: true,
        ..OverviewFilter::default()
    };
    assert!(w.ids(w.hr_all, &late).await.is_empty());
    w.clock.advance(TimeDelta::days(3));
    assert!(only(w.list(w.hr_all, &late).await.unwrap()).overdue);

    // The next step waits for a role, from now on.
    w.approve(w.owner, id).await;
    let second = only(w.list(w.hr_all, &all).await.unwrap());
    // The step moved on to the role of the HR admin.
    assert!(may_decide(w.admin).await);
    assert!(!may_decide(w.owner).await);
    assert_eq!(second.current_step, Some(2));
    assert_eq!(second.assignee_membership_id, None);
    assert_eq!(second.assignee_role_code.as_deref(), Some("hr_admin"));
    assert!(second.assignee_role_name_ar.is_some() && second.assignee_role_name_en.is_some());
    assert!(second.waiting_since.unwrap() > since_first);
    assert!(second.step_due_at.is_none() && !second.overdue);

    // Filters.
    let of_status = |status| OverviewFilter {
        status: Some(status),
        ..OverviewFilter::default()
    };
    let of_type = |code: &str| OverviewFilter {
        request_type_code: Some(code.into()),
        ..OverviewFilter::default()
    };
    let sent = approvals::saudi_date(second.submitted_at.as_datetime());
    let day = |offset: i64| Some(CivilDate::from_naive(sent + TimeDelta::days(offset)));
    let sent_in = |from, to| OverviewFilter {
        from,
        to,
        ..OverviewFilter::default()
    };
    for (filter, fits) in [
        (of_status(RequestStatus::InApproval), true),
        (of_status(RequestStatus::Approved), false),
        (of_type("leave"), true),
        (of_type("loan"), false),
        (sent_in(day(0), day(0)), true),
        (sent_in(day(1), None), false),
        (sent_in(None, day(-1)), false),
    ] {
        assert_eq!(w.ids(w.hr_all, &filter).await.contains(&id), fits);
    }
    for (filter, field, code) in [
        (sent_in(day(1), day(0)), "from", "AFTER_TO"),
        (search(&"x".repeat(101)), "q", "TOO_LONG"),
    ] {
        let refused = w.list(w.hr_all, &filter).await.unwrap_err();
        assert_eq!(refused.details[0].field, field);
        assert_eq!(refused.details[0].code, code);
    }

    // Two pages, and the total is that of both.
    let newer = w.send(w.basma, "leave", json!({"days": 1})).await;
    let hr = caller(w.hr_all);
    let one = overview::list(&engine, &hr, &all, &page(1, None))
        .await
        .unwrap();
    assert_eq!((one.total, one.items[0].id), (2, newer));
    let two = overview::list(
        &engine,
        &hr,
        &all,
        &page(1, one.page.next_cursor().map(str::to_owned)),
    )
    .await
    .unwrap();
    assert_eq!((two.total, two.items[0].id), (2, id));
    assert!(!two.page.has_more());
    w.db.drop_database().await;
}

/// Seeing that a request exists is not seeing what somebody is paid or owes.
#[tokio::test]
async fn amounts_need_the_right_of_their_module() {
    let w = World::new().await;
    let engine = w.engine();
    let run = json!({"month": "2026-11", "employee_count": 3, "gross_total": 987_654_321,
        "deduction_total": 1_000, "net_total": 987_653_321});
    let payroll = w.send(w.ali, "payroll_run", run.clone()).await;
    let borrowed = json!({"kind": "LOAN", "principal": 456_789, "installment_count": 4});
    let loan = w.send(w.ali, "loan", borrowed.clone()).await;

    // The list names no person for a payroll run and carries no fact at all.
    let listed = w
        .list(w.hr_first, &OverviewFilter::default())
        .await
        .unwrap();
    assert_eq!(listed.total, 2);
    let row = listed.items.iter().find(|item| item.id == payroll).unwrap();
    assert!(row.subject.is_none());
    assert_eq!(row.requester.as_ref().unwrap().employee_code, "ALI");
    let text = serde_json::to_string(&listed).unwrap();
    assert!(!text.contains("987654321") && !text.contains("456789"));

    // Payroll is read for the whole company or not at all: HR of one entity gets no totals.
    let detail = requests::get(&engine, &caller(w.hr_first), payroll)
        .await
        .unwrap();
    assert!(detail.facts_withheld);
    assert_eq!(
        detail.request.facts,
        json!({"month": "2026-11", "employee_count": 3})
    );
    // The paper says what the screen says, for whoever may open the request and for nobody else.
    for language in [PayslipLanguage::Ar, PayslipLanguage::En] {
        for id in [payroll, loan] {
            let paper =
                reports::request_print::pdf(&engine, &caller(w.hr_first), &meta(), id, language)
                    .await
                    .unwrap();
            assert!(paper.bytes.starts_with(b"%PDF"));
        }
    }
    let refused = reports::request_print::pdf(
        &engine,
        &caller(w.basma),
        &meta(),
        payroll,
        PayslipLanguage::Ar,
    )
    .await;
    assert_eq!(refused.unwrap_err().code, ErrorCode::Forbidden);

    // Loans are read per person: his right covers ALI.
    let detail = requests::get(&engine, &caller(w.hr_first), loan)
        .await
        .unwrap();
    assert_eq!(
        (detail.facts_withheld, detail.request.facts),
        (false, borrowed)
    );
    // With the right, for the approver and for the one who sent it: everything.
    for reader in [w.hr_all, w.owner, w.ali] {
        let detail = requests::get(&engine, &caller(reader), payroll)
            .await
            .unwrap();
        assert_eq!(
            (detail.facts_withheld, &detail.request.facts),
            (false, &run)
        );
    }
    w.db.drop_database().await;
}

/// T-0298: whoever sent a request reminds about it without `approvals.request.read`, by the same rules.
#[tokio::test]
async fn the_sender_reminds_about_his_own_request() {
    let w = World::new().await;
    let id = w.send(w.ali, "leave", json!({"days": 2})).await;
    let can_remind = async |who| {
        requests::get(&w.engine(), &caller(who), id)
            .await
            .unwrap()
            .can_remind
    };
    assert!(can_remind(w.ali).await);
    assert_eq!(w.remind(w.ali, id).await.unwrap(), 1);
    assert_eq!(w.reminders_of(w.owner).await, 1);
    assert!(!can_remind(w.ali).await);
    for who in [w.ali, w.hr_all] {
        let refused = w.remind(who, id).await.unwrap_err();
        assert_eq!(refused.details[0].code, "ALREADY_SENT_TODAY");
    }
    w.approve(w.owner, id).await;
    w.approve(w.admin, id).await;
    w.clock.advance(TimeDelta::days(1));
    assert!(!can_remind(w.ali).await);
    let refused = w.remind(w.ali, id).await.unwrap_err();
    assert_eq!(refused.details[0].code, "NOT_WAITING");
}

/// T-0298: an approver finds a request by the name or the employee code of its person.
#[tokio::test]
async fn an_approver_searches_by_person() {
    use approvals::my_approvals::{MyApprovalsFilter, list};

    let w = World::new().await;
    let of_ali = w.send(w.ali, "leave", json!({"days": 2})).await;
    let of_basma = w.send(w.basma, "leave", json!({"days": 2})).await;
    for (q, expected) in [
        ("علي", vec![of_ali]),
        ("basma", vec![of_basma]),
        ("type LEAVE", vec![of_basma, of_ali]),
        ("خالد", vec![]),
    ] {
        let filter = MyApprovalsFilter {
            q: Some(q.into()),
            ..MyApprovalsFilter::default()
        };
        let found = list(&w.engine(), &caller(w.owner), &filter, &page(50, None))
            .await
            .unwrap();
        let ids: Vec<_> = found.items.iter().map(|item| item.request.id).collect();
        assert_eq!(ids, expected, "{q}");
    }
}

#[tokio::test]
async fn one_reminder_a_day_goes_to_whoever_may_decide() {
    let w = World::new().await;
    let id = w.send(w.ali, "leave", json!({"days": 2})).await;
    let of_basma = w.send(w.basma, "leave", json!({"days": 2})).await;
    let conflict = |refused: Result<i64, AppError>| {
        let error = refused.unwrap_err();
        assert_eq!(error.code, ErrorCode::Conflict);
        error.details[0].code.clone()
    };
    let shown = || async {
        let found = w
            .list(w.hr_first, &OverviewFilter::default())
            .await
            .unwrap();
        (
            found.items[0].can_remind,
            found.items[0].last_reminded_at.is_some(),
            found.items[0].waiting_since,
        )
    };
    let (can_remind, reminded, since) = shown().await;
    assert_eq!((can_remind, reminded), (true, false));

    // Without the right; out of reach, which answers like a request that does not exist.
    for unknown in [of_basma, Uuid::now_v7()] {
        let refused = w.remind(w.ali, unknown).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::Forbidden);
    }
    for unknown in [of_basma, Uuid::now_v7()] {
        let refused = w.remind(w.hr_first, unknown).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::NotFound);
    }
    // The approver does not remind himself.
    assert_eq!(conflict(w.remind(w.owner, id).await), "NOBODY_TO_REMIND");
    assert_eq!(w.reminders_of(w.owner).await, 0);

    // Once today, whoever presses.
    assert_eq!(w.remind(w.hr_first, id).await.unwrap(), 1);
    assert_eq!(w.reminders_of(w.owner).await, 1);
    assert_eq!(conflict(w.remind(w.hr_all, id).await), "ALREADY_SENT_TODAY");
    // He waits as long as before: a reminder is no new approver.
    assert_eq!(shown().await, (false, true, since));
    let detail = requests::get(&w.engine(), &caller(w.ali), id)
        .await
        .unwrap();
    assert!(detail.last_reminded_at.is_some() && !detail.can_remind);
    w.clock.advance(TimeDelta::days(1));
    assert_eq!(w.remind(w.hr_all, id).await.unwrap(), 1);
    assert_eq!(w.reminders_of(w.owner).await, 2);

    // The next step waits for a role: its members are told, the first approver is not.
    w.approve(w.owner, id).await;
    w.clock.advance(TimeDelta::days(1));
    assert_eq!(w.remind(w.hr_all, id).await.unwrap(), 1);
    assert_eq!(w.reminders_of(w.admin).await, 1);
    assert_eq!(w.reminders_of(w.owner).await, 2);
    w.approve(w.admin, id).await;
    assert_eq!(conflict(w.remind(w.hr_all, id).await), "NOT_WAITING");

    // The history says who reminded about which step; a refused press leaves nothing.
    let (first, all) = (w.hr_first.membership_id, w.hr_all.membership_id);
    assert_eq!(
        w.reminder_lines(id).await,
        [
            (Some(1), Some(first), ActedAs::Own),
            (Some(1), Some(all), ActedAs::Own),
            (Some(2), Some(all), ActedAs::Own),
        ]
    );
    w.db.drop_database().await;
}

/// Pressing "remind" is no part in the request: it opens no amount to whoever pressed.
#[tokio::test]
async fn whoever_reminds_learns_no_amount_by_it() {
    let w = World::new().await;
    let facts = json!({"month": "2026-11", "net_total": 987_653_321});
    let run = w.send(w.ali, "payroll_run", facts).await;
    let withheld = || async {
        requests::get(&w.engine(), &caller(w.hr_first), run)
            .await
            .unwrap()
            .facts_withheld
    };
    assert!(withheld().await);
    assert_eq!(w.remind(w.hr_first, run).await.unwrap(), 1);
    assert_eq!(w.reminder_lines(run).await.len(), 1);
    assert!(withheld().await);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_scan_reminds_before_the_limit_once() {
    let w = World::new().await;
    // Two days to decide.
    let id = w.send(w.ali, "leave", json!({"days": 2})).await;
    // No limit: never by itself.
    w.send(w.ali, "loan", json!({"kind": "LOAN"})).await;
    // Not on the day it reached the approver.
    assert_eq!(w.remind_before_limit(14).await, (0, 0));
    w.clock.advance(TimeDelta::days(1));
    assert_eq!(w.remind_before_limit(0).await, (0, 0));
    assert_eq!(w.remind_before_limit(1).await, (1, 1));
    // Not again for the same approver.
    assert_eq!(w.remind_before_limit(1).await, (0, 0));
    assert_eq!(w.reminders_of(w.owner).await, 1);
    // One line, by nobody.
    let lines = w.reminder_lines(id).await;
    assert_eq!(lines, [(Some(1), None, ActedAs::System)]);

    // After the limit the step's own rule takes over.
    w.send(w.basma, "leave", json!({"days": 2})).await;
    w.clock.advance(TimeDelta::days(3));
    assert_eq!(w.remind_before_limit(14).await, (0, 0));
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_step_of_an_absent_approver_is_taken_over() {
    let w = World::new().await;
    let id = w.send(w.ali, "leave", json!({"days": 2})).await;
    // Holds the right and no step of this path.
    let helper = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Owner,
    )
    .await;

    // The right is its own: reading all requests is not enough. Another company knows nothing.
    let refused = w.hand_over(w.hr_all, id, w.basma).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let refused = w.approve_for(stranger, id).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);

    // Not to the requester, to the approver himself, to oneself, to nobody; not without a reason.
    for (to, code) in [
        (w.ali, "OWN_REQUEST"),
        (w.owner, "SAME_PERSON"),
        (helper, "YOURSELF"),
        (stranger, "NOT_FOUND"),
    ] {
        assert_eq!(code_of(w.hand_over(helper, id, to).await), code);
    }
    let mut input = HandOverInput {
        to_membership_id: w.basma.membership_id,
        activation: w.activation(id).await,
        reason: "away".into(),
    };
    let acting = caller(helper);
    let engine = w.engine();
    assert_eq!(
        code_of(stand_in::hand_over(&engine, &acting, &meta(), id, &input).await),
        "LENGTH"
    );
    // What he saw is no longer true.
    input.reason = AWAY.into();
    input.activation += 1;
    let refused = stand_in::hand_over(&engine, &acting, &meta(), id, &input)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert!(w.taken_from(w.owner).await.is_empty());

    // Given to BASMA: she decides, the first approver no longer does, and he was told.
    let given = w.hand_over(helper, id, w.basma).await.unwrap();
    assert_eq!(given.assignee_membership_id, Some(w.basma.membership_id));
    assert_eq!(given.current_step, Some(1));
    assert_eq!(w.taken_from(w.owner).await, ["HANDED_OVER"]);
    let input = DecisionInput {
        decision: Decision::Approve,
        activation: given.activation,
        comment: None,
    };
    let refused = requests::decide(&engine, &caller(w.owner), &meta(), id, &input)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    w.approve(w.basma, id).await;

    // The second step waits for a role that only the HR admin holds: the owner decides in his place.
    let done = w.approve_for(w.owner, id).await.unwrap();
    assert_eq!(done.status, RequestStatus::Approved);
    assert_eq!(w.taken_from(w.admin).await, ["APPROVED"]);

    // Both names and the reason stay, on the request and in the log.
    let history = requests::get(&engine, &caller(w.ali), id)
        .await
        .unwrap()
        .history;
    let mut taken = history.iter().filter(|line| line.reason.is_some());
    assert!(taken.all(|line| line.acted_as == ActedAs::InPlace));
    let lines: Vec<_> = history
        .iter()
        .filter_map(|line| {
            Some((
                line.reason.as_deref()?,
                line.actor_membership_id?,
                line.on_behalf_of_membership_id?,
                line.comment.as_deref()?,
            ))
        })
        .collect();
    let (admin, owner) = (w.admin.membership_id, w.owner.membership_id);
    assert_eq!(
        lines,
        [
            ("handed_over", helper.membership_id, owner, AWAY),
            ("in_place", owner, admin, AWAY)
        ]
    );
    let log = w.taken_over_in_the_log(id).await;
    assert_eq!(log.len(), 2);
    assert_eq!(
        (log[0].0.as_str(), log[0].1),
        ("approvals.request.hand_over", helper.membership_id)
    );
    assert_eq!(log[0].2["from_membership_id"], json!(owner));
    assert_eq!(log[0].2["to_membership_id"], json!(w.basma.membership_id));
    assert_eq!(log[0].2["reason"], AWAY);
    assert_eq!(
        (log[1].0.as_str(), log[1].1),
        ("approvals.request.decide_for", owner)
    );
    assert_eq!(log[1].2["on_behalf_of_membership_id"], json!(admin));
    assert_eq!(log[1].2["reason"], AWAY);
    w.db.drop_database().await;
}

#[tokio::test]
async fn nobody_decides_two_steps_by_taking_one_over() {
    let w = World::new().await;
    // On his own request nobody acts for the approver.
    let own = w.send(w.admin, "leave", json!({"days": 1})).await;
    assert_eq!(code_of(w.approve_for(w.admin, own).await), "OWN_REQUEST");
    assert_eq!(
        code_of(w.hand_over(w.admin, own, w.basma).await),
        "OWN_REQUEST"
    );

    // The second step waits for the HR admin alone, so he does not take the first.
    let id = w.send(w.ali, "leave", json!({"days": 2})).await;
    assert_eq!(code_of(w.approve_for(w.admin, id).await), "LATER_STEP");
    // The owner decided the first step, so he does not take the second.
    w.approve(w.owner, id).await;
    assert_eq!(code_of(w.approve_for(w.owner, id).await), "DECIDES_TWICE");
    assert_eq!(
        code_of(w.hand_over(w.admin, id, w.basma).await),
        "WAITS_FOR_YOU"
    );

    // With a second HR admin the first may take step 1 over; then step 2 is for the other one, also in
    // the ordinary way, and nobody needs to take it over.
    let second = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrAdmin,
    )
    .await;
    let id = w.send(w.ali, "leave", json!({"days": 3})).await;
    let given = w.approve_for(w.admin, id).await.unwrap();
    assert_eq!(given.current_step, Some(2));
    let input = DecisionInput {
        decision: Decision::Approve,
        activation: given.activation,
        comment: None,
    };
    let again = requests::decide(&w.engine(), &caller(w.admin), &meta(), id, &input).await;
    assert_eq!(code_of(again), "DECIDES_TWICE");
    w.approve(second, id).await;

    // A payroll step is never taken over on an engine that does not know who prepared the run.
    let run = w
        .send(w.ali, "payroll_run", json!({"month": "2026-11"}))
        .await;
    assert_eq!(code_of(w.approve_for(w.admin, run).await), "NOT_ALLOWED");
    w.db.drop_database().await;
}

/// q1109-2: of two people who both decided another step none is sent to the other, and the step still goes on.
#[tokio::test]
async fn two_who_decided_other_steps_are_not_sent_to_each_other() {
    let w = World::new().await;
    let steps = vec![
        person_step(w.owner),
        person_step(w.top),
        role_step("hr_admin"),
    ];
    w.request_type("three_steps", "leave", steps).await;
    let second = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrAdmin,
    )
    .await;
    let engine = w.engine();
    let refusal = async |who: Principal, id: Uuid| {
        let seen = requests::get(&engine, &caller(who), id).await.unwrap();
        assert!(seen.can_decide);
        assert_eq!(seen.can_approve, seen.request.approve_refusal.is_none());
        seen.request
            .approve_refusal
            .map(|refused| (refused.code, refused.next))
    };
    let twice = |next| Some(("DECIDES_TWICE".to_owned(), next));

    // Both can approve step 3: one of them does, and nobody takes it over.
    let id = w.send(w.ali, "three_steps", json!({"days": 1})).await;
    w.approve(w.owner, id).await;
    w.approve(w.top, id).await;
    assert_eq!(
        code_of(w.approve_for(w.owner, id).await),
        "SEVERAL_APPROVERS"
    );

    // One of them took step 1 over: the other one can approve step 3.
    let id = w.send(w.ali, "three_steps", json!({"days": 2})).await;
    w.approve_for(w.admin, id).await.unwrap();
    w.approve(w.top, id).await;
    assert_eq!(
        refusal(w.admin, id).await,
        twice(ApproveNext::AnotherApprover)
    );
    assert_eq!(refusal(second, id).await, None);
    assert_eq!(
        code_of(w.hand_over(second, id, w.basma).await),
        "WAITS_FOR_YOU"
    );
    // q1109-5: that one is away, so it is decided in his place.
    let done = w.approve_for(w.owner, id).await.unwrap();
    assert_eq!(done.status, RequestStatus::Approved);

    // The other one gave step 2 away: neither can, and both read that it has to be handed over.
    let id = w.send(w.ali, "three_steps", json!({"days": 3})).await;
    w.approve_for(w.admin, id).await.unwrap();
    w.hand_over(second, id, w.basma).await.unwrap();
    w.approve(w.basma, id).await;
    for who in [w.admin, second] {
        assert_eq!(refusal(who, id).await, twice(ApproveNext::HandOver));
    }
    let done = w.approve_for(w.owner, id).await.unwrap();
    assert_eq!(done.status, RequestStatus::Approved);
    w.db.drop_database().await;
}

/// Choosing who decides a step counts like deciding it, whichever of the two comes first.
#[tokio::test]
async fn whoever_gives_a_step_away_decides_no_other() {
    let w = World::new().await;
    let role = |role| member_with_role(w.db.migrator(), w.db.app_user(), w.tenant, role);
    // The field and the code of a refusal.
    let of = |refused: Result<ApprovalRequest, AppError>| {
        let detail = refused.unwrap_err().details.remove(0);
        (detail.field, detail.code)
    };
    let about = |field: &str, code: &str| (field.to_owned(), code.to_owned());

    // He alone decides step 2, so he does not choose who decides step 1.
    let id = w.send(w.ali, "leave", json!({"days": 2})).await;
    let refused = w.hand_over(w.admin, id, w.basma).await;
    assert_eq!(of(refused), about("caller", "LATER_STEP"));
    // The owner decided step 1, so he does not choose who decides step 2.
    w.approve(w.owner, id).await;
    let refused = w.hand_over(w.owner, id, w.basma).await;
    assert_eq!(of(refused), about("caller", "DECIDES_TWICE"));

    // Step 1 given away, then step 2: neither decided in a place nor given away as well. The same step
    // may be given away again.
    let helper = role(DefaultRole::Owner).await;
    let id = w.send(w.ali, "leave", json!({"days": 3})).await;
    w.hand_over(helper, id, w.basma).await.unwrap();
    w.hand_over(helper, id, w.hr_all).await.unwrap();
    w.approve(w.hr_all, id).await;
    assert_eq!(
        of(w.approve_for(helper, id).await),
        about("member", "DECIDES_TWICE")
    );
    assert_eq!(
        of(w.hand_over(helper, id, w.basma).await),
        about("caller", "DECIDES_TWICE")
    );

    // Decided in his place by somebody with an employee record: the notice carries who it was.
    let acting = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_admin", DataScope::All)],
    )
    .await;
    let entity = legal_entity(&w.db, w.tenant).await;
    employee(
        &w.db,
        w.tenant,
        entity,
        "ACTING",
        "سامي",
        None,
        Some(acting),
    )
    .await;
    let id = w.send(w.ali, "leave", json!({"days": 5})).await;
    w.approve_for(acting, id).await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let acted: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications n JOIN employees e ON e.tenant_id = n.tenant_id \
           AND e.id::text = n.params ->> 'actor_employee_id' \
         WHERE n.tenant_id = $1 AND n.entity_id = $2 AND e.employee_code = 'ACTING'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(acted, 1);
    tx.commit().await.unwrap();

    // Nor in the ordinary way, by himself or by his delegate: the other HR admin decides step 2. The
    // delegate of the absent owner is told like the owner.
    let second = role(DefaultRole::HrAdmin).await;
    let today = CivilDate::from_naive(approvals::saudi_date(Utc::now()));
    let delegation = DelegationInput {
        from_membership_id: None,
        to_membership_id: w.top.membership_id,
        request_type_id: None,
        starts_on: today,
        ends_on: today,
    };
    approvals::delegations::create(&w.engine(), &caller(w.owner), &meta(), &delegation)
        .await
        .unwrap();
    let id = w.send(w.ali, "leave", json!({"days": 4})).await;
    w.hand_over(w.admin, id, w.basma).await.unwrap();
    assert_eq!(w.taken_from(w.top).await, ["HANDED_OVER"]);
    // The approver reads who got it (the HR admin here has no employee record); the delegate, who may no
    // longer open the request, reads no name.
    let told = |who: Principal| {
        let module = alerts::Alerts::new(
            w.db.app_user().clone(),
            w.clock.clone(),
            Arc::new(PeopleDirectory),
        );
        async move {
            let filter = alerts::inbox::NotificationFilter::default();
            let found = alerts::inbox::list(&module, &caller(who), filter, &page(50, None))
                .await
                .unwrap();
            found
                .items
                .into_iter()
                .find(|one| {
                    one.kind == alerts::NotificationKind::ApprovalStepTaken && one.entity_id == id
                })
                .unwrap()
        }
    };
    let code = |one: &Option<alerts::NotificationEmployee>| {
        one.as_ref().map(|person| person.employee_code.clone())
    };
    let notice = told(w.owner).await;
    assert_eq!(code(&notice.given_to).as_deref(), Some("BASMA"));
    assert_eq!(notice.actor, None);
    let notice = told(w.top).await;
    assert_eq!((code(&notice.given_to), notice.actor), (None, None));
    assert_eq!(notice.params.given_to_employee_id, None);
    w.approve(w.basma, id).await;
    let input = DecisionInput {
        decision: Decision::Approve,
        activation: w.activation(id).await,
        comment: None,
    };
    let again = requests::decide(&w.engine(), &caller(w.admin), &meta(), id, &input).await;
    assert_eq!(of(again), about("member", "DECIDES_TWICE"));
    w.approve(second, id).await;
    w.db.drop_database().await;
}

// --- T-0230 -------------------------------------------------------------------------------------

/// Unread notices that ask `who` to decide.
async fn asked(w: &World, who: Principal) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND recipient_membership_id = $2 \
           AND kind IN ('APPROVAL_WAITING', 'APPROVAL_REMINDER', 'APPROVAL_PENDING_LONG') AND read_at IS NULL",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(who.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

/// "Waits for your decision" goes as soon as it does not; what was left from before goes with the scan.
#[tokio::test]
async fn a_notice_asks_only_while_the_request_waits() {
    let w = World::new().await;
    let id = w.send(w.ali, "leave", json!({"days": 2})).await;
    let other = w.send(w.basma, "leave", json!({"days": 1})).await;
    w.remind(w.hr_all, id).await.unwrap();
    assert_eq!((asked(&w, w.owner).await, asked(&w, w.admin).await), (3, 0));
    // The second step asks somebody else; the first one has nothing more to do with this request.
    w.approve(w.owner, id).await;
    assert_eq!((asked(&w, w.owner).await, asked(&w, w.admin).await), (1, 1));
    w.approve(w.admin, id).await;
    assert_eq!((asked(&w, w.owner).await, asked(&w, w.admin).await), (1, 0));

    // As it was before: notices of a decided request that nobody settled.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE notifications SET read_at = NULL WHERE tenant_id = $1 AND entity_id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((asked(&w, w.owner).await, asked(&w, w.admin).await), (3, 1));
    for settled in [3, 0] {
        let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
        assert_eq!(
            approvals::settle_decided_notices(&mut tx).await.unwrap(),
            settled
        );
        tx.commit().await.unwrap();
    }
    // The request that still waits keeps asking.
    assert_eq!((asked(&w, w.owner).await, asked(&w, w.admin).await), (1, 0));
    let opened = requests::get(&w.engine(), &caller(w.owner), other)
        .await
        .unwrap();
    assert!(opened.can_decide);
    w.db.drop_database().await;
}

/// Whoever does a task for a request reads what it is about: of a leave the days and never its type, of
/// a loan nothing.
#[tokio::test]
async fn the_brief_of_a_task_says_nothing_private() {
    let w = World::new().await;
    let engine = w.engine();
    let facts = json!({"days": 2, "leave_type_code": "sick"});
    let leave = w.send(w.ali, "leave", facts).await;
    let brief = reports::request_print::brief(&engine, &w.tenant, leave)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(brief.title_en, "Type leave");
    assert_eq!(brief.lines.len(), 1);
    assert_eq!(brief.lines[0].en, ["Days", "2"]);
    assert_eq!(brief.lines[0].ar, ["عدد الأيام", "2"]);

    let loan = w.send(w.ali, "loan", json!({"principal": 500_000})).await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    for (tenant, id) in [(w.tenant, loan), (w.tenant, Uuid::now_v7()), (other, leave)] {
        let nothing = reports::request_print::brief(&engine, &tenant, id)
            .await
            .unwrap();
        assert!(nothing.is_none());
    }
    w.db.drop_database().await;
}
