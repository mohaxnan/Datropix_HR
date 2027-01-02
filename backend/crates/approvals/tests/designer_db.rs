//! The request designer (card T-0147, spec 10 §10) against a real database, synthetic data only:
//! template → publish → routing by an answer, form versions kept by old requests, drafts invisible,
//! audience on submit / on behalf / picker, submit limit, answer validation and visibility, answers
//! never in audit / outbox / notifications / jobs, field removal blocked by a condition, no extra
//! fields on a built-in type, file fields (T-0208), timeouts never approve a custom request unless the step says so, no
//! self-approval, draft deletion.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess, Subject};
use approvals::Approvals;
use approvals::audience::Audience;
use approvals::chain::{IfNoActor, OnTimeout, StepActor, StepSpec};
use approvals::condition::Facts;
use approvals::config::{
    AfterApproval, BuiltinType, ChainInput, RequestTemplate, RequestType, RequestTypeInput,
    RequestTypeUpdate, SubmitLimit, SubmitLimitKind, SubmitMode, TypeLifecycle,
};
use approvals::designer::{DryRunInput, PublishInput, RequestFormInput};
use approvals::form::FormField;
use approvals::org::{AudienceCandidate, OrgDirectory, OrgFuture};
use approvals::request_files::{REQUEST_OWNER_TYPE, RequestFiles};
use approvals::requests::{ApprovalRequest, RequestStatus, SubmitInput, SubmitRequest};
use approvals::timeout::TimeoutOutcome;
use audit::RequestMeta;
use chrono::{NaiveDate, TimeDelta, TimeZone, Utc};
use db::TenantTx;
use db::testing::TestDb;
use files::{FileAction, FileOwner};
use kernel::{AppError, ErrorCode, FakeClock, TenantContext};
use serde_json::{Value, json};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, approvals::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;
/// Free text a requester types; it must never leave the request detail.
const SECRET: &str = "synthetic-private-answer-7f3a";

/// Memberships are subjects; managers and audience data per subject.
#[derive(Default, Clone)]
struct FakeOrg {
    managers: HashMap<Uuid, Vec<Uuid>>,
    /// When set, the audience candidates (else: every active membership, no org data).
    candidates: Option<Vec<AudienceCandidate>>,
    /// The `employee.*` facts of a subject (none = no fact).
    facts: HashMap<Uuid, Facts>,
    /// The employee groups that exist, with their members.
    groups: approvals::org::GroupMembers,
}

impl OrgDirectory for FakeOrg {
    fn subject_of_membership<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        id: Uuid,
    ) -> OrgFuture<'a, Option<Uuid>> {
        Box::pin(async move { Ok(Some(id)) })
    }

    fn subject<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        subject_ref: Uuid,
    ) -> OrgFuture<'a, Option<Subject>> {
        let managers = self.managers.get(&subject_ref).cloned().unwrap_or_default();
        Box::pin(async move {
            Ok(Some(Subject {
                membership_id: Some(subject_ref),
                legal_entity_id: None,
                org_units: Vec::new(),
                managers,
            }))
        })
    }

    fn head<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _of: approvals::HeadOf,
        _subject_ref: Uuid,
        _excluded: &'a [Uuid],
    ) -> OrgFuture<'a, Option<Uuid>> {
        Box::pin(async { Ok(None) })
    }

    fn facts<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        subject_ref: Uuid,
        _today: NaiveDate,
    ) -> OrgFuture<'a, Facts> {
        let facts = self.facts.get(&subject_ref).cloned().unwrap_or_default();
        Box::pin(async move { Ok(facts) })
    }

    fn group_members<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        groups: &'a [Uuid],
        only: Option<Uuid>,
        _today: NaiveDate,
    ) -> OrgFuture<'a, approvals::org::GroupMembers> {
        let found = groups
            .iter()
            .filter_map(|group| {
                let members = self.groups.get(group)?;
                let members = members
                    .iter()
                    .copied()
                    .filter(|member| only.is_none_or(|only| only == *member))
                    .collect();
                Some((*group, members))
            })
            .collect();
        Box::pin(async move { Ok(found) })
    }

    fn lock_groups<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        groups: &'a [Uuid],
    ) -> OrgFuture<'a, std::collections::HashSet<Uuid>> {
        let found = groups
            .iter()
            .copied()
            .filter(|group| self.groups.contains_key(group))
            .collect();
        Box::pin(async move { Ok(found) })
    }

    fn audience_candidates<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        only: Option<Uuid>,
    ) -> OrgFuture<'a, Vec<AudienceCandidate>> {
        Box::pin(async move {
            match &self.candidates {
                Some(all) => Ok(all
                    .iter()
                    .filter(|c| only.is_none_or(|id| c.subject_ref == id))
                    .cloned()
                    .collect()),
                None => approvals::org::membership_candidates(tx, only).await,
            }
        })
    }
}

struct World {
    db: TestDb,
    tenant: TenantContext,
    clock: Arc<FakeClock>,
    owner: Principal,
    hr: Principal,
    manager: Principal,
    employee: Principal,
    other: Principal,
    org: FakeOrg,
}

impl World {
    async fn new() -> World {
        let db = TestDb::create().await;
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let make = |role| member_with_role(db.migrator(), db.app_user(), tenant, role);
        let owner = make(DefaultRole::Owner).await;
        let hr = make(DefaultRole::HrAdmin).await;
        let manager = make(DefaultRole::Manager).await;
        let employee = make(DefaultRole::Employee).await;
        let other = make(DefaultRole::Employee).await;
        let mut org = FakeOrg::default();
        org.managers
            .insert(employee.membership_id, vec![manager.membership_id]);
        org.managers
            .insert(other.membership_id, vec![manager.membership_id]);
        World {
            db,
            tenant,
            clock: Arc::new(FakeClock::new(
                Utc.with_ymd_and_hms(2026, 12, 13, 6, 0, 0).unwrap(),
            )),
            owner,
            hr,
            manager,
            employee,
            other,
            org,
        }
    }

    fn engine(&self) -> Approvals {
        Approvals::new(
            self.db.app_user().clone(),
            Arc::new(self.org.clone()),
            self.clock.clone(),
        )
    }

    fn caller(&self, principal: Principal) -> Caller<'static> {
        Caller {
            principal,
            access: &ACCESS,
        }
    }

    /// A designer type (no code → DRAFT), optionally from a template.
    async fn designer_type(&self, name: &str, template: Option<RequestTemplate>) -> RequestType {
        approvals::config::create_type(
            &self.engine(),
            &self.caller(self.hr),
            &RequestMeta::default(),
            &RequestTypeInput {
                name_ar: format!("{name} ع"),
                name_en: name.into(),
                template,
                description_ar: Some("وصف تجريبي".into()),
                ..RequestTypeInput::default()
            },
        )
        .await
        .unwrap()
    }

    async fn put_form(&self, id: Uuid, fields: Value) -> Result<Vec<FormField>, AppError> {
        let fields: Vec<FormField> = serde_json::from_value(fields).unwrap();
        approvals::designer::put_form(
            &self.engine(),
            &self.caller(self.hr),
            id,
            &RequestFormInput { fields },
        )
        .await
        .map(|form| form.fields)
    }

    async fn publish(&self, id: Uuid) -> RequestType {
        let check = approvals::designer::publish_check(&self.engine(), &self.caller(self.hr), id)
            .await
            .unwrap();
        assert_eq!(check.errors, [], "publish check of {id}");
        approvals::designer::publish(
            &self.engine(),
            &self.caller(self.hr),
            &RequestMeta::default(),
            id,
            &PublishInput {
                expected_draft_version: check.next_version,
            },
        )
        .await
        .unwrap()
    }

    async fn submit(
        &self,
        by: Principal,
        code: &str,
        subject: Option<Uuid>,
        answers: Value,
    ) -> Result<ApprovalRequest, AppError> {
        approvals::requests::submit(
            &self.engine(),
            &self.caller(by),
            &RequestMeta::default(),
            SubmitRequest {
                request_type_code: code.into(),
                subject_ref: subject,
                entity_ref: None,
                facts: None,
                answers: Some(answers),
            },
        )
        .await
    }

    /// As the owning module does it: in the module's own transaction.
    async fn submit_as_module(
        &self,
        by: Principal,
        input: &SubmitRequest,
    ) -> Result<ApprovalRequest, AppError> {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await?;
        let request = approvals::requests::submit_in_with_answers(
            &self.engine(),
            &mut tx,
            &self.caller(by),
            &RequestMeta::default(),
            input,
        )
        .await?;
        tx.commit().await?;
        Ok(request)
    }

    /// Writes a form version around the designer (one stored before a rule).
    async fn store_form(&self, type_id: Uuid, version: i32, fields: Value, published: bool) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query(
            "INSERT INTO approval_form_versions (tenant_id, request_type_id, version, fields, created_by_membership_id) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(type_id)
        .bind(version)
        .bind(fields)
        .bind(self.hr.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
        if published {
            sqlx::query(
                "UPDATE approval_form_versions SET published_at = now(), published_by_membership_id = $3 \
                 WHERE request_type_id = $1 AND version = $2",
            )
            .bind(type_id)
            .bind(version)
            .bind(self.hr.membership_id)
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query(
                "UPDATE approval_request_types SET published_form_version = $2 WHERE id = $1",
            )
            .bind(type_id)
            .bind(version)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    /// Writes `steps` into a path around the save checks (a path stored before a rule).
    async fn store_steps(&self, chain: Uuid, steps: &[StepSpec]) {
        let mut tx = self.db.migrator().begin().await.unwrap();
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(self.tenant.tenant_id.as_uuid().to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("UPDATE approval_chains SET steps = $2 WHERE id = $1")
            .bind(chain)
            .bind(serde_json::to_value(steps).unwrap())
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn chain(
        &self,
        type_id: Uuid,
        priority: i32,
        condition: Option<Value>,
        steps: Vec<StepSpec>,
    ) -> Uuid {
        approvals::config::create_chain(
            &self.engine(),
            &self.caller(self.hr),
            &RequestMeta::default(),
            type_id,
            &ChainInput {
                after_actions: None,
                name: format!("chain {priority}"),
                priority,
                condition,
                steps,
                active: true,
            },
        )
        .await
        .unwrap()
        .id
    }

    /// A file `by` sent before his request, as the files module stores it. `status`: where it got to.
    async fn unsent_file(&self, by: Principal, status: &str) -> Uuid {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let tenant = *self.tenant.tenant_id.as_uuid();
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
             uploaded_by_membership_id) VALUES ($1, 'unsent', gen_random_uuid(), $2, 'application/pdf', 10, \
             sha256('synthetic'::bytea), $3) RETURNING id",
        )
        .bind(tenant)
        .bind(format!("{SECRET}.pdf"))
        .bind(by.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        for step in ["QUARANTINED", status] {
            if status == "AWAITING_UPLOAD" {
                break;
            }
            sqlx::query(
                "UPDATE files SET status = $3, uploaded_at = now(), scanned_at = now(), scanner = 'test' \
                 WHERE tenant_id = $1 AND id = $2",
            )
            .bind(tenant)
            .bind(id)
            .bind(step)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
        id
    }

    /// Owner and status of a file.
    async fn file(&self, id: Uuid) -> (String, Uuid, String) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query_as(
            "SELECT owner_type, owner_id, status FROM files WHERE tenant_id = $1 AND id = $2",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
    }

    /// What the files module is told when `who` wants to do `action` with a file of the request.
    async fn file_right(
        &self,
        who: Principal,
        request: Uuid,
        action: FileAction,
    ) -> Result<(), ErrorCode> {
        let mut tx = self.db.app_user().begin_tenant(&who.tenant).await.unwrap();
        RequestFiles(self.engine())
            .authorize(&mut tx, &self.caller(who), request, action)
            .await
            .map_err(|error| error.code)
    }

    /// Rows of `table` (whole row as text) of this tenant that contain `needle`, read as the table
    /// owner (FORCE RLS: the tenant is set first), so no runtime-role policy hides a row.
    async fn rows_containing(&self, table: &str, needle: &str) -> i64 {
        let mut tx = self.db.migrator().begin().await.unwrap();
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(self.tenant.tenant_id.as_uuid().to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        // Audited: `table` is one of the constant names below.
        let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} t WHERE t::text LIKE '%' || $1 || '%'"
        )))
        .bind(needle)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        count
    }
}

fn role_step(code: &str, sla_days: u16, on_timeout: OnTimeout) -> StepSpec {
    StepSpec {
        actor: StepActor::Role,
        membership_id: None,
        role_code: Some(code.into()),
        manager_level: None,
        sla_days,
        on_timeout,
        if_no_actor: None,
        reassign_to_membership_id: None,
    }
}

fn codes(error: &AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect()
}

/// §10.1 + §10.3: the expense template routes by the amount; a republished form gives new requests
/// version 2 while an older request keeps version 1, its fields and its path.
#[tokio::test]
async fn expense_template_routes_by_amount_and_old_requests_keep_their_version() {
    let w = World::new().await;
    let expense = w
        .designer_type("Expense claim", Some(RequestTemplate::ExpenseClaim))
        .await;
    assert_eq!(expense.lifecycle, TypeLifecycle::Draft);
    assert!(expense.code.starts_with("c_") && expense.code.len() == 10);
    let published = w.publish(expense.id).await;
    assert_eq!(published.published_form_version, Some(1));
    assert_eq!(published.fields_count, 4);

    let answers = |amount: i64| json!({"f1": "o1", "f2": amount, "f3": "2026-12-13", "f4": SECRET});
    let big = w
        .submit(w.employee, &expense.code, None, answers(125_000))
        .await
        .unwrap();
    let small = w
        .submit(w.other, &expense.code, None, answers(50_000))
        .await
        .unwrap();
    let world = &w;
    let steps = |id| async move {
        approvals::requests::get(&world.engine(), &world.caller(world.hr), id)
            .await
            .unwrap()
    };
    let big_detail = steps(big.id).await;
    assert_eq!(
        big_detail.steps.len(),
        3,
        "above 1,000.00: manager → finance → HR"
    );
    assert_eq!(
        steps(small.id).await.steps.len(),
        2,
        "up to 1,000.00: manager → finance"
    );
    assert_eq!(big.form_version, Some(1));
    // Condition facts are scalars only: the free text never becomes a fact.
    assert_eq!(big.facts, json!({"f1": "o1", "f2": 125_000, "f3": 0}));

    // Version 2: a new field. The old request keeps version 1 and its 4 fields and 3 steps.
    let mut fields = big_detail.form_fields.clone();
    fields.push(
        serde_json::from_value(
            json!({"field_type": "YES_NO", "label_ar": "عاجل", "label_en": "Urgent"}),
        )
        .unwrap(),
    );
    w.put_form(expense.id, serde_json::to_value(&fields).unwrap())
        .await
        .unwrap();
    assert!(
        approvals::designer::get_form(&w.engine(), &w.caller(w.hr), expense.id, Some("draft"))
            .await
            .unwrap()
            .version
            == 2
    );
    assert_eq!(w.publish(expense.id).await.published_form_version, Some(2));
    let newer = w
        .submit(
            w.employee,
            &expense.code,
            None,
            json!({"f1": "o2", "f2": 100, "f3": "2026-12-12", "f5": true}),
        )
        .await
        .unwrap();
    assert_eq!(newer.form_version, Some(2));
    let old = steps(big.id).await;
    assert_eq!(old.form_version, Some(1));
    assert_eq!(old.form_fields.len(), 4);
    assert_eq!(old.steps.len(), 3);
    assert_eq!(old.answers.unwrap()["f4"], json!(SECRET));
    // A published version is immutable in the database.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let changed = sqlx::query(
        "UPDATE approval_form_versions SET fields = '[]' WHERE tenant_id = $1 AND version = 1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await;
    assert!(changed.is_err(), "published form versions never change");
}

/// §10.2: a draft is invisible in the picker; a submit or a dry-run of it is refused.
#[tokio::test]
async fn a_draft_type_is_invisible_and_cannot_be_submitted() {
    let w = World::new().await;
    let draft = w
        .designer_type("Draft only", Some(RequestTemplate::GeneralHr))
        .await;
    let available = approvals::designer::available(&w.engine(), &w.caller(w.employee), None)
        .await
        .unwrap();
    assert!(available.items.iter().all(|t| t.id != draft.id));
    let error = w
        .submit(
            w.employee,
            &draft.code,
            None,
            json!({"f1": "o1", "f2": "x"}),
        )
        .await
        .unwrap_err();
    assert_eq!(
        codes(&error),
        [("request_type_code".to_owned(), "NOT_FOUND".to_owned())]
    );
    let error = approvals::designer::dry_run(
        &w.engine(),
        &w.caller(w.employee),
        &DryRunInput {
            request_type_id: draft.id,
            subject_employee_id: None,
            answers: None,
            use_draft: false,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // The designer's test tab may dry-run the draft (writes nothing).
    let tested = approvals::designer::dry_run(
        &w.engine(),
        &w.caller(w.hr),
        &DryRunInput {
            request_type_id: draft.id,
            subject_employee_id: Some(w.employee.membership_id),
            answers: Some(json!({"f1": "o1", "f2": "x"})),
            use_draft: true,
        },
    )
    .await
    .unwrap();
    assert!(tested.eligible);
    assert_eq!(tested.answer_errors, []);
    assert_eq!(tested.steps.len(), 1);
    assert_eq!(
        tested.steps[0].assignee_role_code.as_deref(),
        Some("hr_admin")
    );
}

/// §10.4: "unit Jeddah + at least 6 months of service" with one exclusion — the picker, submit and
/// on-behalf submit agree (403 NOT_ELIGIBLE otherwise).
#[tokio::test]
async fn audience_is_enforced_on_submit_on_behalf_and_in_the_picker() {
    let mut w = World::new().await;
    let jeddah = Uuid::now_v7();
    let candidate = |p: &Principal, units: Vec<Uuid>, hired: NaiveDate| AudienceCandidate {
        subject_ref: p.membership_id,
        membership_id: Some(p.membership_id),
        legal_entity_id: None,
        org_units: units,
        hire_date: Some(hired),
    };
    let long_ago = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
    w.org.candidates = Some(vec![
        candidate(&w.employee, vec![jeddah], long_ago),
        candidate(
            &w.other,
            vec![jeddah],
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
        ),
        candidate(&w.manager, vec![jeddah], long_ago),
        candidate(&w.hr, vec![Uuid::now_v7()], long_ago),
    ]);
    let kind = w
        .designer_type("Jeddah request", Some(RequestTemplate::GeneralHr))
        .await;
    let audience = Audience {
        org_unit_ids: vec![jeddah],
        min_service_months: Some(6),
        exclude: vec![w.manager.membership_id],
        ..Audience::default()
    };
    let preview =
        approvals::designer::preview_audience(&w.engine(), &w.caller(w.hr), kind.id, &audience)
            .await
            .unwrap();
    assert_eq!(preview.count, 1);
    assert_eq!(preview.sample, [w.employee.membership_id]);
    approvals::config::set_audience(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        kind.id,
        &audience,
    )
    .await
    .unwrap();
    w.publish(kind.id).await;
    let answers = json!({"f1": "o1", "f2": "synthetic"});
    for (who, eligible) in [(w.employee, true), (w.other, false), (w.manager, false)] {
        let listed = approvals::designer::available(&w.engine(), &w.caller(who), None)
            .await
            .unwrap()
            .items
            .iter()
            .any(|t| t.id == kind.id);
        assert_eq!(listed, eligible);
        // s383-3: a dry run of someone not eligible says only that (no path, no approver).
        let dry = approvals::designer::dry_run(
            &w.engine(),
            &w.caller(who),
            &DryRunInput {
                request_type_id: kind.id,
                subject_employee_id: None,
                answers: Some(answers.clone()),
                use_draft: false,
            },
        )
        .await
        .unwrap();
        assert_eq!(dry.eligible, eligible);
        assert_eq!(dry.chain_id.is_some(), eligible);
        assert_eq!(dry.steps.is_empty(), !eligible);
        let submitted = w.submit(who, &kind.code, None, answers.clone()).await;
        if eligible {
            submitted.unwrap();
        } else {
            let error = submitted.unwrap_err();
            assert_eq!(error.code, ErrorCode::Forbidden);
            assert_eq!(
                codes(&error),
                [("request_type_code".to_owned(), "NOT_ELIGIBLE".to_owned())]
            );
        }
    }
    // On behalf: HR may submit for people in scope, but never past the audience.
    let error = w
        .submit(
            w.hr,
            &kind.code,
            Some(w.other.membership_id),
            answers.clone(),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let for_other =
        approvals::designer::available(&w.engine(), &w.caller(w.hr), Some(w.other.membership_id))
            .await
            .unwrap();
    assert!(for_other.items.iter().all(|t| t.id != kind.id));
}

/// §10.5: "once every 30 days" — the second submit inside 30 days is 409 with the next allowed date.
#[tokio::test]
async fn a_submit_limit_refuses_with_the_next_allowed_date() {
    let w = World::new().await;
    // The limit counts from the row's created_at (database time), so this test runs on today's date.
    w.clock.set(Utc::now());
    let kind = w
        .designer_type("Monthly request", Some(RequestTemplate::GeneralHr))
        .await;
    approvals::config::update_type(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        kind.id,
        &RequestTypeUpdate {
            name_ar: kind.name_ar.clone(),
            name_en: kind.name_en.clone(),
            enabled: true,
            submit_mode: SubmitMode::Both,
            category: None,
            description_ar: None,
            description_en: None,
            submit_limit: Some(SubmitLimit {
                kind: SubmitLimitKind::EveryNDays,
                days: Some(30),
            }),
            requester_can_cancel: Some(false),
            reference_prefix: Some("HR".into()),
        },
    )
    .await
    .unwrap();
    w.publish(kind.id).await;
    let answers = json!({"f1": "o2", "f2": "synthetic"});
    let first = w
        .submit(w.employee, &kind.code, None, answers.clone())
        .await
        .unwrap();
    let riyadh = chrono::FixedOffset::east_opt(3 * 3600).unwrap();
    let next_allowed = (first.submitted_at.as_datetime().with_timezone(&riyadh)
        + TimeDelta::days(30))
    .date_naive()
    .to_string();
    let error = w
        .submit(w.employee, &kind.code, None, answers.clone())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(
        codes(&error),
        [
            ("request_type_code".to_owned(), "LIMIT_REACHED".to_owned()),
            ("next_allowed_on".to_owned(), next_allowed.clone())
        ]
    );
    let listed = approvals::designer::available(&w.engine(), &w.caller(w.employee), None)
        .await
        .unwrap();
    let item = listed.items.iter().find(|t| t.id == kind.id).unwrap();
    assert!(item.limit_reached);
    assert_eq!(
        item.next_allowed_on.unwrap().as_naive().to_string(),
        next_allowed
    );
    // Another employee is not limited; 30 days later the employee may submit again.
    w.submit(w.other, &kind.code, None, answers.clone())
        .await
        .unwrap();
    // The type says the requester may not cancel: only cancel_any (HR admin) may.
    let refused = approvals::requests::cancel(
        &w.engine(),
        &w.caller(w.employee),
        &RequestMeta::default(),
        first.id,
        &approvals::requests::CancelInput { comment: None },
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    w.clock.advance(TimeDelta::days(30));
    w.submit(w.employee, &kind.code, None, answers)
        .await
        .unwrap();
}

/// §10.6 + §10.8: answers are validated on the server; they are visible to the requester, the
/// deciders and HR in reach only — never to the subject alone — and never land in the audit log,
/// the outbox, the job queue or a notification.
#[tokio::test]
async fn answers_are_validated_shown_only_to_the_right_people_and_never_leak() {
    let w = World::new().await;
    let kind = w
        .designer_type("General", Some(RequestTemplate::GeneralHr))
        .await;
    let id = kind.id;
    // The general template's path is HR admin; route it through the manager instead.
    w.chain(
        id,
        10,
        Some(json!({"field": "request.f1", "op": "eq", "value": "o3"})),
        vec![StepSpec {
            actor: StepActor::DirectManager,
            membership_id: None,
            role_code: None,
            manager_level: Some(1),
            sla_days: 0,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        }],
    )
    .await;
    approvals::config::set_after_approval(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        id,
        &AfterApproval {
            notify_role_codes: vec!["hr_admin".into()],
            ..AfterApproval::default()
        },
    )
    .await
    .unwrap();
    w.publish(id).await;
    let error = w
        .submit(w.employee, &kind.code, None, json!({"f1": "o9", "f9": 1}))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(
        codes(&error),
        [
            ("answers.f9".to_owned(), "UNKNOWN_FIELD".to_owned()),
            ("answers.f1".to_owned(), "INVALID_VALUE".to_owned()),
            ("answers.f2".to_owned(), "REQUIRED".to_owned()),
        ]
    );
    // Facts are not accepted on a form type (they come from the answers).
    let error = approvals::requests::submit(
        &w.engine(),
        &w.caller(w.employee),
        &RequestMeta::default(),
        SubmitRequest {
            request_type_code: kind.code.clone(),
            subject_ref: None,
            entity_ref: None,
            facts: Some(json!({"f1": "o3"})),
            answers: Some(json!({"f1": "o1", "f2": "x"})),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&error),
        [("facts".to_owned(), "NOT_ALLOWED".to_owned())]
    );

    let request = w
        .submit(
            w.employee,
            &kind.code,
            None,
            json!({"f1": "o3", "f2": SECRET}),
        )
        .await
        .unwrap();
    assert_eq!(
        request.assignee_membership_id,
        Some(w.manager.membership_id)
    );
    let (world, request_id) = (&w, request.id);
    let detail = |who: Principal| async move {
        approvals::requests::get(&world.engine(), &world.caller(who), request_id).await
    };
    assert_eq!(
        detail(w.employee).await.unwrap().answers.unwrap()["f2"],
        json!(SECRET)
    );
    assert_eq!(
        detail(w.manager).await.unwrap().answers.unwrap()["f2"],
        json!(SECRET)
    );
    assert_eq!(
        detail(w.hr).await.unwrap().answers.unwrap()["f2"],
        json!(SECRET)
    );
    assert_eq!(
        detail(w.other).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    // The manager approves: notices go out (requester, hr_admin role) without the answers.
    approvals::requests::decide(
        &w.engine(),
        &w.caller(w.manager),
        &RequestMeta::default(),
        request.id,
        &approvals::requests::DecisionInput {
            decision: approvals::requests::Decision::Approve,
            activation: request.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        detail(w.employee).await.unwrap().request.status,
        RequestStatus::Approved
    );

    // On behalf: HR submits for the employee; the employee (subject, not requester) sees no answers.
    let behalf = w
        .submit(
            w.hr,
            &kind.code,
            Some(w.employee.membership_id),
            json!({"f1": "o1", "f2": SECRET}),
        )
        .await
        .unwrap();
    let seen = approvals::requests::get(&w.engine(), &w.caller(w.employee), behalf.id)
        .await
        .unwrap();
    assert_eq!(seen.answers, None);
    assert_eq!(seen.form_fields.len(), 2);
    // Nor how many files it has (q1166-1).
    let file = w.unsent_file(w.hr, "CLEAN").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE files SET owner_type = $3, owner_id = $4 WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(file)
        .bind(REQUEST_OWNER_TYPE)
        .bind(behalf.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for (who, count) in [(w.employee, 0), (w.hr, 1)] {
        let seen = approvals::requests::get(&w.engine(), &w.caller(who), behalf.id).await;
        assert_eq!(seen.unwrap().request.attachment_count, count);
    }

    for table in [
        "audit_events",
        "outbox_events",
        "jobs",
        "notifications",
        "approval_history",
    ] {
        assert_eq!(
            w.rows_containing(table, SECRET).await,
            0,
            "answers leaked into {table}"
        );
    }
    assert!(
        w.rows_containing("notifications", &kind.code).await > 0,
        "the notices exist"
    );
}

/// T-0236: the person a request is about is told of its end when somebody else sent it, unless the type
/// says no to that outcome. The one who sent it is always told.
#[tokio::test]
async fn the_person_a_request_is_about_is_told_unless_the_type_says_no() {
    use approvals::requests::{Decision, DecisionInput, decide};

    let w = World::new().await;
    let kind = w
        .designer_type("General", Some(RequestTemplate::GeneralHr))
        .await;
    // Nothing stored: both are on, and a body that does not name them says the same.
    let default = AfterApproval::default();
    assert!(default.notify_subject_on_approve && default.notify_subject_on_reject);
    assert_eq!(kind.after_approval, default);
    assert_eq!(
        serde_json::from_value::<AfterApproval>(json!({})).unwrap(),
        default
    );
    let mut step = role_step("hr_admin", 0, OnTimeout::Escalate);
    step.actor = StepActor::DirectManager;
    step.role_code = None;
    step.manager_level = Some(1);
    let to_manager = json!({"field": "request.f1", "op": "eq", "value": "o3"});
    w.chain(kind.id, 10, Some(to_manager), vec![step]).await;
    w.publish(kind.id).await;

    // (told of the approval, told of the refusal, named among the people of the type too)
    for (on_approve, on_reject, named) in [
        (true, true, false),
        (false, true, false),
        (true, false, false),
        (false, false, true),
        (true, true, true),
    ] {
        let named_people = if named {
            vec![w.employee.membership_id]
        } else {
            Vec::new()
        };
        let after = AfterApproval {
            notify_subject_on_approve: on_approve,
            notify_subject_on_reject: on_reject,
            notify_membership_ids: named_people,
            ..AfterApproval::default()
        };
        let saved = approvals::config::set_after_approval(
            &w.engine(),
            &w.caller(w.hr),
            &RequestMeta::default(),
            kind.id,
            &after,
        )
        .await
        .unwrap();
        assert_eq!(saved.after_approval, after);
        for (decision, notice, told) in [
            (Decision::Approve, "REQUEST_APPROVED", on_approve || named),
            (Decision::Reject, "REQUEST_REJECTED", on_reject),
        ] {
            for (sender, subject) in [(w.hr, Some(w.employee.membership_id)), (w.employee, None)] {
                let answers = json!({"f1": "o3", "f2": "synthetic"});
                let request = w
                    .submit(sender, &kind.code, subject, answers)
                    .await
                    .unwrap();
                let input = DecisionInput {
                    decision,
                    activation: request.activation,
                    comment: Some("synthetic".into()),
                };
                decide(
                    &w.engine(),
                    &w.caller(w.manager),
                    &RequestMeta::default(),
                    request.id,
                    &input,
                )
                .await
                .unwrap();
                let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
                let recipients: Vec<Uuid> = sqlx::query_scalar(
                    "SELECT recipient_membership_id FROM notifications \
                     WHERE tenant_id = $1 AND entity_id = $2 AND kind = $3",
                )
                .bind(w.tenant.tenant_id.as_uuid())
                .bind(request.id)
                .bind(notice)
                .fetch_all(&mut *tx)
                .await
                .unwrap();
                tx.commit().await.unwrap();
                let times = |who: Principal| {
                    let his = |id: &&Uuid| **id == who.membership_id;
                    recipients.iter().filter(his).count()
                };
                let case = format!("{after:?} {notice} on behalf {}", subject.is_some());
                assert_eq!(times(sender), 1, "the sender, {case}");
                if subject.is_some() {
                    assert_eq!(times(w.employee), usize::from(told), "{case}");
                }
            }
        }
    }
}

/// Migration 0188: in every company, what was stored while the two switches did nothing says "told" once.
#[tokio::test]
async fn the_switches_of_every_company_start_as_told() {
    const READ: &str =
        "SELECT after_approval, updated_at FROM approval_request_types WHERE id = $1";
    type Row = (Option<Value>, chrono::DateTime<Utc>);

    let w = World::new().await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let second = tenant_with_roles(migrator, app, &REGISTRY).await;
    let second_hr = member_with_role(migrator, app, second, DefaultRole::HrAdmin).await;
    let mut stored = Vec::new();
    for (tenant, hr) in [(w.tenant, w.hr), (second, second_hr)] {
        for name in ["Saved", "Never saved"] {
            let kind = approvals::config::create_type(
                &w.engine(),
                &w.caller(hr),
                &RequestMeta::default(),
                &RequestTypeInput {
                    name_ar: format!("{name} ع"),
                    name_en: name.into(),
                    ..RequestTypeInput::default()
                },
            )
            .await
            .unwrap();
            let before = (name == "Saved").then(|| {
                json!({"notify_subject_on_approve": false, "notify_subject_on_reject": false,
                    "notify_manager_on_approve": true, "notify_role_codes": ["hr_admin"],
                    "notify_membership_ids": []})
            });
            let mut tx = app.begin_tenant(&tenant).await.unwrap();
            sqlx::query("UPDATE approval_request_types SET after_approval = $2 WHERE id = $1")
                .bind(kind.id)
                .bind(&before)
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            stored.push((tenant, kind.id, before));
        }
    }
    let read = async |tenant: TenantContext, id: Uuid| -> Row {
        let mut tx = app.begin_tenant(&tenant).await.unwrap();
        let row = sqlx::query_as(READ)
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        row
    };
    let mut before = Vec::new();
    for (tenant, id, _) in &stored {
        before.push(read(*tenant, *id).await);
    }

    // The role that migrates is held by the forced policy: without the file's own step it reaches nothing.
    let reached = sqlx::query(
        "UPDATE approval_request_types SET enabled = enabled WHERE after_approval IS NOT NULL",
    )
    .execute(migrator)
    .await
    .unwrap();
    assert_eq!(reached.rows_affected(), 0);

    let mut tx = migrator.begin().await.unwrap();
    sqlx::raw_sql(include_str!(
        "../../../migrations/0188_approval_tell_the_subject.sql"
    ))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    for ((tenant, id, was), (_, updated_at)) in stored.iter().zip(&before) {
        let expected = was.clone().map(|mut value| {
            value["notify_subject_on_approve"] = json!(true);
            value["notify_subject_on_reject"] = json!(true);
            value
        });
        assert_eq!(read(*tenant, *id).await, (expected, *updated_at));
    }
    // The policy is forced again and the clock of the row runs again.
    let (forced, trigger): (bool, String) = sqlx::query_as(
        "SELECT c.relforcerowsecurity, t.tgenabled::text FROM pg_class c JOIN pg_trigger t ON t.tgrelid = c.oid \
         WHERE c.oid = 'approval_request_types'::regclass AND t.tgname = 'approval_request_types_set_updated_at'",
    )
    .fetch_one(migrator)
    .await
    .unwrap();
    assert!(forced);
    assert_eq!(trigger, "O");
}

/// T-0236: a published company type without a draft is checked with its published form: a path that asks
/// for one of its fields is no fault, and nothing counts as removed. A path that names no such field is.
#[tokio::test]
async fn a_published_type_without_a_draft_is_checked_with_its_published_form() {
    let w = World::new().await;
    let (engine, hr) = (w.engine(), w.caller(w.hr));
    let kind = w
        .designer_type("Expense", Some(RequestTemplate::ExpenseClaim))
        .await;
    let chains = approvals::config::list_chains(&engine, &hr, kind.id)
        .await
        .unwrap();
    assert!(chains.items.iter().any(|chain| chain.condition.is_some()));
    assert!(w.publish(kind.id).await.publishable);

    let nothing_new = [("NOTHING_TO_PUBLISH", "form")];
    let check = approvals::designer::publish_check(&engine, &hr, kind.id)
        .await
        .unwrap();
    let errors: Vec<_> = check
        .errors
        .iter()
        .map(|issue| (issue.code.as_str(), issue.path.as_str()))
        .collect();
    assert_eq!(errors, nothing_new);
    assert!(check.warnings.iter().all(|w| w.code != "FIELD_REMOVED"));
    assert!(check.changes.is_empty());
    let listed = approvals::designer::get_type(&engine, &hr, kind.id)
        .await
        .unwrap();
    assert!(listed.takes_fields && !listed.has_draft_form && listed.publishable);

    // Its fields are enough without a description.
    let bare = RequestTypeUpdate {
        name_ar: kind.name_ar.clone(),
        name_en: kind.name_en.clone(),
        enabled: true,
        submit_mode: SubmitMode::Both,
        category: None,
        description_ar: Some(String::new()),
        description_en: Some(String::new()),
        submit_limit: None,
        requester_can_cancel: None,
        reference_prefix: None,
    };
    let meta = RequestMeta::default();
    let bare = approvals::config::update_type(&engine, &hr, &meta, kind.id, &bare)
        .await
        .unwrap();
    assert!(bare.description_ar.is_none() && bare.description_en.is_none());
    assert!(bare.publishable);

    // A path that asks for a field the published form does not have is still a fault.
    let wrong = w
        .chain(
            kind.id,
            50,
            Some(json!({"field": "request.f99", "op": "eq", "value": 1})),
            vec![role_step("hr_admin", 0, OnTimeout::Escalate)],
        )
        .await;
    let check = approvals::designer::publish_check(&engine, &hr, kind.id)
        .await
        .unwrap();
    let missing: Vec<&str> = check
        .errors
        .iter()
        .filter(|issue| issue.code == "CONDITION_FIELD_MISSING")
        .map(|issue| issue.path.as_str())
        .collect();
    assert_eq!(missing, [format!("chains[{wrong}].condition")]);
    let listed = approvals::designer::get_type(&engine, &hr, kind.id)
        .await
        .unwrap();
    assert!(!listed.publishable);
}

/// §10.7: deleting a field a chain condition uses is blocked, naming the chain.
#[tokio::test]
async fn removing_a_field_used_in_a_condition_is_blocked() {
    let w = World::new().await;
    let kind = w
        .designer_type("Expense", Some(RequestTemplate::ExpenseClaim))
        .await;
    let form = approvals::designer::get_form(&w.engine(), &w.caller(w.hr), kind.id, None)
        .await
        .unwrap();
    let without_amount: Vec<&FormField> = form.fields.iter().filter(|f| f.key() != "f2").collect();
    let error = w
        .put_form(kind.id, serde_json::to_value(&without_amount).unwrap())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    let chains = approvals::config::list_chains(&w.engine(), &w.caller(w.hr), kind.id)
        .await
        .unwrap();
    let above = chains.items.iter().find(|c| c.condition.is_some()).unwrap();
    assert_eq!(
        codes(&error),
        [(
            format!("chains[{}]", above.id),
            "FIELD_USED_IN_CONDITION".to_owned()
        )]
    );
    // Removing an unused field works and is reported as a removal at publish.
    let without_details: Vec<&FormField> = form.fields.iter().filter(|f| f.key() != "f4").collect();
    w.put_form(kind.id, serde_json::to_value(&without_details).unwrap())
        .await
        .unwrap();
    // The type is still a draft: the change list is against nothing published (all ADDED).
    let check = approvals::designer::publish_check(&w.engine(), &w.caller(w.hr), kind.id)
        .await
        .unwrap();
    assert_eq!(check.changes.len(), 3);
}

/// T-0236: a built-in type takes no extra field. What a company stored on one before is kept and
/// readable, nothing uses it, and the module's own submits keep working unchanged.
#[tokio::test]
async fn a_builtin_type_takes_no_extra_field_and_keeps_what_was_stored() {
    let w = World::new().await;
    let leave = approvals::config::create_type(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        &RequestTypeInput {
            code: Some("leave.synthetic".into()),
            name_ar: "إجازة".into(),
            name_en: "Leave".into(),
            module: Some("leave".into()),
            ..RequestTypeInput::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(leave.lifecycle, TypeLifecycle::Published);
    w.chain(
        leave.id,
        0,
        None,
        vec![role_step("owner", 0, OnTimeout::Escalate)],
    )
    .await;
    // Before any form: exactly the old behaviour (facts in, no form version).
    let module_submit = SubmitRequest::from(&SubmitInput {
        request_type_code: "leave.synthetic".into(),
        subject_ref: None,
        entity_ref: Some(Uuid::now_v7()),
        facts: Some(json!({"days": 3})),
    });
    let before = w
        .submit_as_module(w.employee, &module_submit)
        .await
        .unwrap();
    assert_eq!(before.form_version, None);
    // Stored before the rule: a published field, and a draft that adds a required amount.
    let trip = json!({"key": "f1", "field_type": "SHORT_TEXT", "label_ar": "رقم الرحلة",
        "label_en": "Trip number", "max_length": 20});
    let cost = json!({"key": "f2", "field_type": "AMOUNT", "label_ar": "التكلفة",
        "label_en": "Cost", "required": true});
    w.store_form(leave.id, 1, json!([trip]), true).await;
    w.store_form(leave.id, 2, json!([trip, cost]), false).await;
    // No door changes, publishes or drops it.
    let not_allowed = [("fields".to_owned(), "NOT_ALLOWED".to_owned())];
    let error = w.put_form(leave.id, json!([trip])).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(codes(&error), not_allowed);
    let error = w.put_form(leave.id, json!([])).await.unwrap_err();
    assert_eq!(codes(&error), not_allowed);
    let (engine, hr) = (w.engine(), w.caller(w.hr));
    let error = approvals::designer::discard_draft(&engine, &hr, leave.id)
        .await
        .unwrap_err();
    assert_eq!(codes(&error), not_allowed);
    let publish = PublishInput {
        expected_draft_version: 2,
    };
    let error =
        approvals::designer::publish(&engine, &hr, &RequestMeta::default(), leave.id, &publish)
            .await
            .unwrap_err();
    assert_eq!(
        codes(&error),
        [("form".to_owned(), "NOTHING_TO_PUBLISH".to_owned())]
    );
    for (version, keys) in [("draft", vec!["f1", "f2"]), ("published", vec!["f1"])] {
        let form = approvals::designer::get_form(&engine, &hr, leave.id, Some(version))
            .await
            .unwrap();
        let stored: Vec<&str> = form.fields.iter().map(FormField::key).collect();
        assert_eq!(stored, keys, "{version}");
    }
    // Nothing uses it: the designer's list, the facts of a condition, the page that sends, the trial.
    let seen = approvals::designer::get_type(&engine, &hr, leave.id)
        .await
        .unwrap();
    assert!(!seen.takes_fields && !seen.has_draft_form && seen.publishable);
    assert_eq!(seen.fields_count, 0);
    let facts = approvals::designer::condition_facts(&engine, &hr, leave.id)
        .await
        .unwrap();
    assert!(facts.facts.iter().all(|fact| fact.field_type.is_none()));
    let offered = approvals::designer::available(&engine, &w.caller(w.employee), None)
        .await
        .unwrap();
    let offered = offered.items.iter().find(|t| t.id == leave.id).unwrap();
    assert!(offered.fields.is_empty());
    for use_draft in [false, true] {
        let input = DryRunInput {
            request_type_id: leave.id,
            subject_employee_id: None,
            answers: None,
            use_draft,
        };
        let who = if use_draft { w.hr } else { w.employee };
        let dry = approvals::designer::dry_run(&engine, &w.caller(who), &input)
            .await
            .unwrap();
        assert!(dry.answer_errors.is_empty(), "draft {use_draft}");
    }
    // The module (no answers) still submits exactly as before.
    let after = w.submit_as_module(w.other, &module_submit).await.unwrap();
    assert_eq!(after.form_version, None);
    assert_eq!(after.facts, json!({"days": 3}));
    // A request that was sent with answers keeps them; the module's facts stay.
    let extra_submit = SubmitRequest {
        request_type_code: "leave.synthetic".into(),
        subject_ref: None,
        entity_ref: Some(Uuid::now_v7()),
        facts: Some(json!({"days": 2})),
        answers: Some(json!({"f1": "SV-123"})),
    };
    let with_extra = w.submit_as_module(w.manager, &extra_submit).await.unwrap();
    // The stored field does not open the API's submit for it (T-0188).
    let by_hand = w
        .submit(w.manager, "leave.synthetic", None, json!({"f1": "SV-123"}))
        .await
        .unwrap_err();
    assert_eq!(
        codes(&by_hand),
        [(
            "request_type_code".to_owned(),
            "STARTS_IN_MODULE".to_owned()
        )]
    );
    assert_eq!(with_extra.form_version, Some(1));
    assert_eq!(with_extra.facts, json!({"days": 2}));
    // Resubmitted (T-0186): the answers may be corrected, the module's facts may not.
    approvals::requests::decide(
        &w.engine(),
        &w.caller(w.owner),
        &RequestMeta::default(),
        with_extra.id,
        &approvals::requests::DecisionInput {
            decision: approvals::requests::Decision::Return,
            activation: with_extra.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
    let again = approvals::requests::resubmit(
        &w.engine(),
        &w.caller(w.manager),
        &RequestMeta::default(),
        with_extra.id,
        &approvals::requests::ResubmitInput {
            facts: Some(json!({"days": 1})),
            comment: None,
            answers: Some(json!({"f1": "SV-456"})),
        },
    )
    .await
    .unwrap();
    assert_eq!(again.facts, json!({"days": 2}));
    let detail = approvals::requests::get(&w.engine(), &w.caller(w.manager), with_extra.id)
        .await
        .unwrap();
    assert_eq!(detail.answers.unwrap()["f1"], json!("SV-456"));
}

/// T-0208: a required file field. The request is not sent without its file, takes it over, shows it to
/// the people who see the answers only, and changes it only when it was returned.
#[tokio::test]
async fn a_request_takes_its_files_and_only_the_right_people_open_them() {
    let w = World::new().await;
    let kind = w.designer_type("Papers", None).await;
    w.put_form(
        kind.id,
        json!([{"field_type": "ATTACHMENT", "label_ar": "المستند", "label_en": "Paper", "required": true, "max_files": 2}]),
    )
    .await
    .unwrap();
    w.publish(kind.id).await;
    let refused = |answers: Value| {
        let (w, code) = (&w, &kind.code);
        async move { codes(&w.submit(w.employee, code, None, answers).await.unwrap_err()) }
    };
    let on_f1 = |code: &str| vec![("answers.f1".to_owned(), code.to_owned())];
    assert_eq!(refused(json!({})).await, on_f1("REQUIRED"));
    let good = w.unsent_file(w.employee, "CLEAN").await;
    for (status, by, code) in [
        ("AWAITING_UPLOAD", w.employee, "NOT_UPLOADED"),
        ("INFECTED", w.employee, "HARMFUL"),
        ("SCAN_FAILED", w.employee, "CHECK_FAILED"),
        ("CLEAN", w.other, "NOT_FOUND"),
    ] {
        let bad = w.unsent_file(by, status).await;
        assert_eq!(refused(json!({"f1": [good, bad]})).await, on_f1(code));
    }
    // Refused: the good file waits where it was.
    assert_eq!(w.file(good).await.0, "unsent");

    // Still being checked is enough to send it.
    let checking = w.unsent_file(w.employee, "QUARANTINED").await;
    let request = w
        .submit(
            w.employee,
            &kind.code,
            None,
            json!({"f1": [good, checking]}),
        )
        .await
        .unwrap();
    let here = |status: &str| (REQUEST_OWNER_TYPE.to_owned(), request.id, status.to_owned());
    assert_eq!(w.file(good).await, here("CLEAN"));
    assert_eq!(w.file(checking).await, here("QUARANTINED"));
    // The list says how many there are (T-0298).
    let page = kernel::PageRequest::new(None, None).unwrap();
    let mine = approvals::requests::list_mine(&w.engine(), &w.caller(w.employee), &page)
        .await
        .unwrap();
    let listed = mine.items.iter().find(|item| item.id == request.id);
    assert_eq!(listed.map(|item| item.attachment_count), Some(2));
    // One file never answers two requests.
    assert_eq!(refused(json!({"f1": [good]})).await, on_f1("NOT_FOUND"));

    for who in [w.employee, w.hr] {
        for action in [FileAction::Open, FileAction::CheckAgain] {
            assert_eq!(w.file_right(who, request.id, action).await, Ok(()));
        }
        for action in [FileAction::Attach, FileAction::Remove] {
            assert_eq!(
                w.file_right(who, request.id, action).await,
                Err(ErrorCode::Forbidden)
            );
        }
    }
    // Neither a colleague nor a manager who does not decide it learns that it exists.
    for (who, id) in [
        (w.other, request.id),
        (w.manager, request.id),
        (w.hr, Uuid::now_v7()),
    ] {
        assert_eq!(
            w.file_right(who, id, FileAction::Open).await,
            Err(ErrorCode::NotFound)
        );
    }
    // Sent by HR about the employee: he sees the request, neither its answers nor its files.
    let about = w.unsent_file(w.hr, "CLEAN").await;
    let behalf = w
        .submit(
            w.hr,
            &kind.code,
            Some(w.employee.membership_id),
            json!({"f1": [about]}),
        )
        .await
        .unwrap();
    assert_eq!(
        w.file_right(w.employee, behalf.id, FileAction::Open).await,
        Err(ErrorCode::Forbidden)
    );

    // Returned: one file stays, one goes, one comes.
    approvals::requests::decide(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        request.id,
        &approvals::requests::DecisionInput {
            decision: approvals::requests::Decision::Return,
            activation: request.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
    let better = w.unsent_file(w.employee, "CLEAN").await;
    approvals::requests::resubmit(
        &w.engine(),
        &w.caller(w.employee),
        &RequestMeta::default(),
        request.id,
        &approvals::requests::ResubmitInput {
            facts: None,
            comment: None,
            answers: Some(json!({"f1": [good, better]})),
        },
    )
    .await
    .unwrap();
    assert_eq!(w.file(good).await, here("CLEAN"));
    assert_eq!(w.file(better).await, here("CLEAN"));
    assert_eq!(w.file(checking).await, here("REMOVED"));

    // A file's name stays in the file store.
    for table in [
        "approval_requests",
        "audit_events",
        "outbox_events",
        "jobs",
        "notifications",
    ] {
        assert_eq!(w.rows_containing(table, SECRET).await, 0, "{table}");
    }
}

/// A timeout never approves a company-defined request (T-0236): refused on save, blocked at the publish
/// check, and a path stored before the rule goes up the line.
#[tokio::test]
async fn a_timeout_never_approves_a_custom_request() {
    let w = World::new().await;
    let mut ids = Vec::new();
    for (name, on_timeout) in [
        ("Skip type", OnTimeout::AutoSkip),
        ("Approve type", OnTimeout::AutoApprove),
    ] {
        let kind = w
            .designer_type(name, Some(RequestTemplate::GeneralHr))
            .await;
        // Replace the fallback by one step with a 1-day timeout.
        let chains = approvals::config::list_chains(&w.engine(), &w.caller(w.hr), kind.id)
            .await
            .unwrap();
        let chain = chains.items[0].id;
        let silent = role_step("manager", 1, on_timeout);
        let save = |steps: Vec<StepSpec>| {
            let input = ChainInput {
                after_actions: None,
                name: "Timed".into(),
                priority: 0,
                condition: None,
                steps,
                active: true,
            };
            let w = &w;
            async move {
                let meta = RequestMeta::default();
                approvals::config::update_chain(
                    &w.engine(),
                    &w.caller(w.hr),
                    &meta,
                    chain,
                    None,
                    &input,
                )
                .await
            }
        };
        let error = save(vec![silent.clone()]).await.unwrap_err();
        let refused = |path: &str| (path.to_owned(), "NOT_ON_LAST_STEP".to_owned());
        assert_eq!(codes(&error), [refused("steps[0].on_timeout")]);
        // A step before the last one may be passed by silence: this form asks for no amount.
        let person = role_step("manager", 1, OnTimeout::Escalate);
        save(vec![silent.clone(), person.clone()]).await.unwrap();
        save(vec![person]).await.unwrap();
        w.publish(kind.id).await;
        w.store_steps(chain, &[silent]).await;
        let check = approvals::designer::publish_check(&w.engine(), &w.caller(w.hr), kind.id)
            .await
            .unwrap();
        let path = format!("chains[{chain}].steps[0].on_timeout");
        assert!(
            check
                .errors
                .iter()
                .any(|e| (e.path.clone(), e.code.clone()) == refused(&path))
        );
        let request = w
            .submit(w.employee, &kind.code, None, json!({"f1": "o1", "f2": "x"}))
            .await
            .unwrap();
        ids.push((request.id, request.activation));
    }
    w.clock.advance(TimeDelta::days(2));
    let mut outcomes = Vec::new();
    for (id, activation) in &ids {
        let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
        outcomes.push(
            approvals::timeout::handle(&w.engine(), &mut tx, *id, *activation)
                .await
                .unwrap(),
        );
        tx.commit().await.unwrap();
    }
    assert_eq!(
        outcomes,
        [TimeoutOutcome::Escalated, TimeoutOutcome::Escalated]
    );
    let world = &w;
    let status = |id| async move {
        approvals::requests::get(&world.engine(), &world.caller(world.hr), id)
            .await
            .unwrap()
            .request
            .status
    };
    assert_eq!(status(ids[0].0).await, RequestStatus::InApproval);
    assert_eq!(status(ids[1].0).await, RequestStatus::InApproval);
}

/// T-0236: a form that asks for an amount carries money, so silence decides none of its steps.
#[tokio::test]
async fn silence_decides_no_step_of_a_form_with_an_amount() {
    let w = World::new().await;
    let kind = w
        .designer_type("Expense", Some(RequestTemplate::ExpenseClaim))
        .await;
    let steps = vec![
        role_step("manager", 1, OnTimeout::AutoSkip),
        role_step("hr_admin", 0, OnTimeout::Escalate),
    ];
    let error = approvals::config::create_chain(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        kind.id,
        &ChainInput {
            after_actions: None,
            name: "Silent".into(),
            priority: 77,
            condition: None,
            steps: steps.clone(),
            active: true,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&error),
        [(
            "steps[0].on_timeout".to_owned(),
            "NOT_ALLOWED_FOR_MONEY".to_owned()
        )]
    );
    // Stored before the rule: the time limit hands the step on, it does not pass it.
    w.publish(kind.id).await;
    let chains = approvals::config::list_chains(&w.engine(), &w.caller(w.hr), kind.id)
        .await
        .unwrap();
    for chain in &chains.items {
        w.store_steps(chain.id, &steps).await;
    }
    let answers = json!({"f1": "o1", "f2": 50_000, "f3": "2026-12-13", "f4": "x"});
    let request = w
        .submit(w.employee, &kind.code, None, answers)
        .await
        .unwrap();
    w.clock.advance(TimeDelta::days(2));
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let outcome = approvals::timeout::handle(&w.engine(), &mut tx, request.id, request.activation)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(outcome, TimeoutOutcome::Escalated);
    let after = approvals::requests::get(&w.engine(), &w.caller(w.hr), request.id)
        .await
        .unwrap()
        .request;
    assert_eq!(after.current_step, Some(1));
}

/// Nobody decides his own request through a custom type: the only HR admin submits, the HR-admin
/// step goes to the owner, and he cannot decide it himself.
#[tokio::test]
async fn nobody_approves_his_own_custom_request() {
    let w = World::new().await;
    let kind = w
        .designer_type("Own", Some(RequestTemplate::GeneralHr))
        .await;
    w.publish(kind.id).await;
    let own = w
        .submit(w.hr, &kind.code, None, json!({"f1": "o1", "f2": "x"}))
        .await
        .unwrap();
    assert_eq!(own.assignee_role_code.as_deref(), Some("owner"));
    let error = approvals::requests::decide(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        own.id,
        &approvals::requests::DecisionInput {
            decision: approvals::requests::Decision::Approve,
            activation: own.activation,
            comment: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // The owner may.
    approvals::requests::decide(
        &w.engine(),
        &w.caller(w.owner),
        &RequestMeta::default(),
        own.id,
        &approvals::requests::DecisionInput {
            decision: approvals::requests::Decision::Approve,
            activation: own.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
}

/// Publish refuses a type whose paths can end with nobody (no fallback) and a type without fields;
/// only a never-published draft can be deleted; a stale publish is 409.
#[tokio::test]
async fn publish_guards_and_draft_deletion() {
    let w = World::new().await;
    let blank = approvals::config::create_type(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        &RequestTypeInput {
            name_ar: "فارغ".into(),
            name_en: "Blank".into(),
            ..RequestTypeInput::default()
        },
    )
    .await
    .unwrap();
    // Name uniqueness in the designer.
    let clash = approvals::config::create_type(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        &RequestTypeInput {
            name_ar: "آخر".into(),
            name_en: "BLANK".into(),
            ..RequestTypeInput::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&clash),
        [("name_en".to_owned(), "DUPLICATE".to_owned())]
    );
    let chains = approvals::config::list_chains(&w.engine(), &w.caller(w.hr), blank.id)
        .await
        .unwrap();
    assert_eq!(
        chains.items.len(),
        1,
        "a fallback chain comes with every designer type"
    );
    approvals::config::update_chain(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        chains.items[0].id,
        None,
        &ChainInput {
            after_actions: None,
            name: "Conditional".into(),
            priority: 0,
            condition: Some(json!({"field": "request.f1", "op": "eq", "value": true})),
            steps: vec![role_step("hr_admin", 0, OnTimeout::Escalate)],
            active: true,
        },
    )
    .await
    .unwrap();
    let check = approvals::designer::publish_check(&w.engine(), &w.caller(w.hr), blank.id)
        .await
        .unwrap();
    let errors: Vec<&str> = check.errors.iter().map(|e| e.code.as_str()).collect();
    assert_eq!(
        errors,
        ["NO_FIELDS", "NO_FALLBACK", "CONDITION_FIELD_MISSING"]
    );
    let refused = approvals::designer::publish(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        blank.id,
        &PublishInput {
            expected_draft_version: 1,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::ValidationFailed);
    // The never-published draft is deleted with its chain.
    approvals::config::delete_type(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        blank.id,
    )
    .await
    .unwrap();
    assert!(
        approvals::config::list_types(&w.engine(), &w.caller(w.hr))
            .await
            .unwrap()
            .items
            .iter()
            .all(|t| t.id != blank.id)
    );

    let general = w
        .designer_type("General", Some(RequestTemplate::GeneralHr))
        .await;
    let stale = approvals::designer::publish(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        general.id,
        &PublishInput {
            expected_draft_version: 7,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    w.publish(general.id).await;
    let error = approvals::config::delete_type(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        general.id,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    // Configuration needs approvals.type.manage.
    let denied = approvals::designer::publish_check(&w.engine(), &w.caller(w.employee), general.id)
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
}

/// §3.4 "if no approver: skip" skips a middle step (SKIP history row) but never the last one; a
/// RETURNED form request is resubmitted with corrected answers, validated against its own version.
#[tokio::test]
async fn a_step_without_approver_can_be_skipped_and_returned_answers_can_be_corrected() {
    let w = World::new().await;
    let kind = w
        .designer_type("Skip type", Some(RequestTemplate::GeneralHr))
        .await;
    let chains = approvals::config::list_chains(&w.engine(), &w.caller(w.hr), kind.id)
        .await
        .unwrap();
    // `hr_officer` has no member in this tenant: step 1 is skipped, step 2 (manager) decides.
    let mut missing = role_step("hr_officer", 0, OnTimeout::Escalate);
    missing.if_no_actor = Some(approvals::chain::IfNoActor::Skip);
    approvals::config::update_chain(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        chains.items[0].id,
        None,
        &ChainInput {
            after_actions: None,
            name: "Skip then manager".into(),
            priority: 0,
            condition: None,
            steps: vec![
                missing.clone(),
                role_step("manager", 0, OnTimeout::Escalate),
            ],
            active: true,
        },
    )
    .await
    .unwrap();
    w.publish(kind.id).await;
    let request = w
        .submit(
            w.employee,
            &kind.code,
            None,
            json!({"f1": "o1", "f2": "first"}),
        )
        .await
        .unwrap();
    assert_eq!(request.current_step, Some(2));
    assert_eq!(request.assignee_role_code.as_deref(), Some("manager"));
    let detail = approvals::requests::get(&w.engine(), &w.caller(w.employee), request.id)
        .await
        .unwrap();
    assert!(detail.history.iter().any(|h| h.step == Some(1)
        && h.event == approvals::requests::HistoryEvent::Skip
        && h.reason.as_deref() == Some("no_actor")));
    // Returned → resubmitted with corrected answers (an invalid one is refused).
    let returned = approvals::requests::decide(
        &w.engine(),
        &w.caller(w.manager),
        &RequestMeta::default(),
        request.id,
        &approvals::requests::DecisionInput {
            decision: approvals::requests::Decision::Return,
            activation: request.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(returned.status, RequestStatus::Returned);
    let resubmit = |answers: Value| approvals::requests::ResubmitInput {
        facts: None,
        comment: None,
        answers: Some(answers),
    };
    let error = approvals::requests::resubmit(
        &w.engine(),
        &w.caller(w.employee),
        &RequestMeta::default(),
        request.id,
        &resubmit(json!({"f1": "o9", "f2": "x"})),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&error),
        [("answers.f1".to_owned(), "INVALID_VALUE".to_owned())]
    );
    approvals::requests::resubmit(
        &w.engine(),
        &w.caller(w.employee),
        &RequestMeta::default(),
        request.id,
        &resubmit(json!({"f1": "o2", "f2": "corrected"})),
    )
    .await
    .unwrap();
    let again = approvals::requests::get(&w.engine(), &w.caller(w.employee), request.id)
        .await
        .unwrap();
    assert_eq!(again.answers.unwrap()["f2"], json!("corrected"));
    assert_eq!(again.request.facts, json!({"f1": "o2"}));
    assert_eq!(again.request.form_version, Some(1));

    // The last step is never skipped: alone and without approver it escalates to HR admin.
    let kind2 = w
        .designer_type("Last skip", Some(RequestTemplate::GeneralHr))
        .await;
    let chains = approvals::config::list_chains(&w.engine(), &w.caller(w.hr), kind2.id)
        .await
        .unwrap();
    approvals::config::update_chain(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        chains.items[0].id,
        None,
        &ChainInput {
            after_actions: None,
            name: "Only missing".into(),
            priority: 0,
            condition: None,
            steps: vec![missing],
            active: true,
        },
    )
    .await
    .unwrap();
    w.publish(kind2.id).await;
    let last = w
        .submit(
            w.employee,
            &kind2.code,
            None,
            json!({"f1": "o1", "f2": "x"}),
        )
        .await
        .unwrap();
    assert_eq!(last.status, RequestStatus::InApproval);
    assert_eq!(last.assignee_role_code.as_deref(), Some("hr_admin"));
}

/// T-0160 (s383-1): on a money type (here the loans type) a path may not let the clock approve:
/// AUTO_APPROVE and AUTO_SKIP anywhere and SKIP on the last step are refused on save; a path stored
/// before the rule escalates at its timeout, stays pending and leaves an audit row. A built-in type
/// missing from `approvals::money` is refused.
#[tokio::test]
async fn a_timeout_never_approves_a_money_request() {
    let w = World::new().await;
    let builtin = |code: &'static str, module: &'static str| BuiltinType {
        code,
        module,
        name_ar: "نوع مالي تجريبي",
        name_en: "Synthetic money type",
        default_steps: vec![role_step("hr_admin", 1, OnTimeout::Escalate)],
    };
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let unknown = approvals::config::ensure_builtin_type(&mut tx, &builtin("bonus", "bonus"))
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::Internal);
    approvals::config::ensure_builtin_type(&mut tx, &builtin("loan", "loans"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let loan = approvals::config::list_types(&w.engine(), &w.caller(w.hr))
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|t| t.code == "loan")
        .unwrap();
    let chain_id = approvals::config::list_chains(&w.engine(), &w.caller(w.hr), loan.id)
        .await
        .unwrap()
        .items[0]
        .id;
    let mut skip_last = role_step("hr_admin", 1, OnTimeout::Escalate);
    skip_last.if_no_actor = Some(IfNoActor::Skip);
    let cases = [
        (
            vec![role_step("hr_admin", 1, OnTimeout::AutoApprove)],
            "steps[0].on_timeout",
        ),
        (
            vec![
                role_step("manager", 1, OnTimeout::AutoSkip),
                role_step("hr_admin", 1, OnTimeout::Escalate),
            ],
            "steps[0].on_timeout",
        ),
        (vec![skip_last], "steps[0].if_no_actor"),
    ];
    for (steps, field) in cases {
        let input = ChainInput {
            after_actions: None,
            name: "Default".into(),
            priority: 0,
            condition: None,
            steps,
            active: true,
        };
        let meta = RequestMeta::default();
        let error = approvals::config::update_chain(
            &w.engine(),
            &w.caller(w.hr),
            &meta,
            chain_id,
            None,
            &input,
        )
        .await
        .unwrap_err();
        assert_eq!(
            codes(&error),
            [(field.to_owned(), "NOT_ALLOWED_FOR_MONEY".to_owned())]
        );
    }
    // A path stored before the rule: the last step says AUTO_SKIP.
    let stored = json!([
        {"actor": "ROLE", "role_code": "hr_admin", "sla_days": 1, "on_timeout": "AUTO_SKIP"}
    ]);
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE approval_chains SET steps = $2 WHERE id = $1")
        .bind(chain_id)
        .bind(&stored)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let submit = SubmitRequest::from(&SubmitInput {
        request_type_code: "loan".into(),
        subject_ref: None,
        entity_ref: Some(Uuid::now_v7()),
        facts: Some(json!({"amount_halalas": 500_000})),
    });
    let request = w.submit_as_module(w.employee, &submit).await.unwrap();
    w.clock.advance(TimeDelta::days(2));
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let outcome = approvals::timeout::handle(&w.engine(), &mut tx, request.id, request.activation)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(outcome, TimeoutOutcome::Escalated);
    let after = approvals::requests::get(&w.engine(), &w.caller(w.hr), request.id)
        .await
        .unwrap()
        .request;
    assert_eq!(after.status, RequestStatus::InApproval);
    assert_eq!(after.assignee_role_code.as_deref(), Some("owner"));
    let held = w
        .rows_containing("audit_events", "approvals.request.timeout_held")
        .await;
    assert_eq!(held, 1);
}

/// q569-1: a path reorder sends every chain it moves with the version it read; a chain changed in
/// between is refused (409 STALE_VERSION) and stays as the other person left it.
#[tokio::test]
async fn a_chain_change_names_the_version_it_read() {
    let w = World::new().await;
    let kind = w
        .designer_type("Reorder type", Some(RequestTemplate::GeneralHr))
        .await;
    let chains = approvals::config::list_chains(&w.engine(), &w.caller(w.hr), kind.id)
        .await
        .unwrap();
    let read = chains.items[0].clone();
    let change = |name: &str, priority: i32| ChainInput {
        after_actions: None,
        name: name.into(),
        priority,
        condition: read.condition.clone(),
        steps: read.steps.clone(),
        active: read.active,
    };
    let update = async |expected: Option<i32>, input: ChainInput| {
        approvals::config::update_chain(
            &w.engine(),
            &w.caller(w.hr),
            &RequestMeta::default(),
            read.id,
            expected,
            &input,
        )
        .await
    };

    // Somebody else saves the chain first (with the version he read).
    let theirs = update(Some(read.version), change("Their edit", read.priority))
        .await
        .unwrap();
    assert_eq!(theirs.version, read.version + 1);
    // The reorder still holds the old copy: refused, nothing written.
    let error = update(Some(read.version), change("Reordered", read.priority + 5))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(
        codes(&error),
        [("expected_version".to_owned(), "STALE_VERSION".to_owned())]
    );
    let now = approvals::config::list_chains(&w.engine(), &w.caller(w.hr), kind.id)
        .await
        .unwrap();
    assert_eq!(now.items[0].name, "Their edit");
    assert_eq!(now.items[0].version, theirs.version);
    // Read again, then the reorder goes through.
    let moved = update(
        Some(theirs.version),
        change("Their edit", read.priority + 5),
    )
    .await
    .unwrap();
    assert_eq!(moved.priority, read.priority + 5);
    assert_eq!(moved.version, theirs.version + 1);
}

/// T-0236 slice 6 (A2): the catalogue lists what a condition may read; every fact of it is saved and
/// evaluated; a fact outside it, a wrong operator and a wrong value are refused on save; a path
/// saved before the catalogue can still be reordered.
#[tokio::test]
async fn a_path_condition_reads_the_facts_of_the_catalogue_and_no_other() {
    let mut w = World::new().await;
    let unit = Uuid::now_v7().to_string();
    let place = Uuid::now_v7().to_string();
    let boss = Uuid::now_v7().to_string();
    w.org.facts.insert(
        w.employee.membership_id,
        json!({
            "legal_entity_id": Uuid::now_v7().to_string(), "org_unit_id": unit,
            "work_location_id": place, "position_id": Uuid::now_v7().to_string(),
            "manager_id": boss, "contract_type": "FIXED", "service_months": 14, "in_probation": false
        })
        .as_object()
        .cloned()
        .unwrap(),
    );
    let leave = approvals::config::create_type(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        &RequestTypeInput {
            code: Some("leave".into()),
            name_ar: "إجازة".into(),
            name_en: "Leave".into(),
            module: Some("leave".into()),
            ..RequestTypeInput::default()
        },
    )
    .await
    .unwrap();

    // The catalogue: the module's facts, the engine's fact, the employee facts; designers only.
    let catalogue = approvals::designer::condition_facts(&w.engine(), &w.caller(w.hr), leave.id)
        .await
        .unwrap();
    assert!(!catalogue.open_request_facts);
    let fields: Vec<&str> = catalogue.facts.iter().map(|f| f.field.as_str()).collect();
    assert_eq!(
        fields,
        [
            "request.leave_type_code",
            "request.days",
            "request.on_behalf",
            "employee.legal_entity_id",
            "employee.org_unit_id",
            "employee.work_location_id",
            "employee.position_id",
            "employee.manager_id",
            "employee.contract_type",
            "employee.service_months",
            "employee.in_probation",
            "employee.org_unit_ids",
            "employee.manager_ids_above",
            "employee.group_ids",
        ]
    );
    let error = approvals::designer::condition_facts(&w.engine(), &w.caller(w.employee), leave.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // Saved and evaluated: one path per employee fact, each above the one before; the dry run of
    // the employee takes the newest, the other employee (no facts) falls to the last path.
    let fallback = w
        .chain(
            leave.id,
            0,
            None,
            vec![role_step("owner", 0, OnTimeout::Escalate)],
        )
        .await;
    let dry = async |w: &World, who: Principal| {
        approvals::designer::dry_run(
            &w.engine(),
            &w.caller(who),
            &DryRunInput {
                request_type_id: leave.id,
                subject_employee_id: None,
                answers: None,
                use_draft: false,
            },
        )
        .await
        .unwrap()
        .chain_id
    };
    let conditions = [
        json!({"field": "employee.org_unit_id", "op": "in", "value": [unit]}),
        json!({"field": "employee.work_location_id", "op": "eq", "value": place}),
        json!({"field": "employee.manager_id", "op": "eq", "value": boss}),
        json!({"field": "employee.position_id", "op": "is_set"}),
        json!({"field": "employee.legal_entity_id", "op": "is_set"}),
        json!({"field": "employee.contract_type", "op": "eq", "value": "FIXED"}),
        json!({"field": "employee.service_months", "op": "gte", "value": 12}),
        json!({"all": [
            {"field": "employee.in_probation", "op": "eq", "value": false},
            {"field": "request.on_behalf", "op": "eq", "value": false}
        ]}),
    ];
    for (i, condition) in conditions.into_iter().enumerate() {
        let priority = 10 + i32::try_from(i).unwrap();
        let chain = w
            .chain(
                leave.id,
                priority,
                Some(condition),
                vec![role_step("hr_admin", 0, OnTimeout::Escalate)],
            )
            .await;
        assert_eq!(dry(&w, w.employee).await, Some(chain), "path {priority}");
        assert_eq!(dry(&w, w.other).await, Some(fallback), "path {priority}");
    }

    // Refused on save: outside the catalogue, a wrong operator, a wrong value.
    let save = async |w: &World, condition: Value| {
        approvals::config::create_chain(
            &w.engine(),
            &w.caller(w.hr),
            &RequestMeta::default(),
            leave.id,
            &ChainInput {
                after_actions: None,
                name: "refused".into(),
                priority: 99,
                condition: Some(condition),
                steps: vec![role_step("hr_admin", 0, OnTimeout::Escalate)],
                active: true,
            },
        )
        .await
        .unwrap_err()
    };
    for (condition, field, code) in [
        (
            json!({"field": "employee.grade", "op": "eq", "value": "g7"}),
            "condition.field",
            "UNKNOWN_FACT",
        ),
        (
            json!({"field": "request.principal", "op": "gt", "value": 1}),
            "condition.field",
            "UNKNOWN_FACT",
        ),
        (
            json!({"any": [{"field": "request.days", "op": "gt", "value": 5},
                           {"field": "employee.in_probation", "op": "in", "value": [true]}]}),
            "condition.any[1].op",
            "NOT_FOR_THIS_FACT",
        ),
        (
            json!({"field": "request.days", "op": "gt", "value": "five"}),
            "condition.value",
            "INVALID_VALUE",
        ),
    ] {
        let error = save(&w, condition).await;
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(codes(&error), [(field.to_owned(), code.to_owned())]);
    }

    // A path saved before the catalogue keeps its condition while it is not changed (reorder,
    // rename); changing the condition must fit the catalogue.
    let old = json!({"field": "employee.grade", "op": "eq", "value": "g7"});
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE approval_chains SET condition = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(fallback)
        .bind(&old)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let update = async |w: &World, condition: Value| {
        approvals::config::update_chain(
            &w.engine(),
            &w.caller(w.hr),
            &RequestMeta::default(),
            fallback,
            None,
            &ChainInput {
                after_actions: None,
                name: "moved".into(),
                priority: 1,
                condition: Some(condition),
                steps: vec![role_step("owner", 0, OnTimeout::Escalate)],
                active: true,
            },
        )
        .await
    };
    let moved = update(&w, old.clone()).await.unwrap();
    assert_eq!((moved.priority, moved.condition), (1, Some(old)));
    let error = update(
        &w,
        json!({"field": "employee.grade", "op": "eq", "value": "g8"}),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&error),
        [("condition.field".to_owned(), "UNKNOWN_FACT".to_owned())]
    );

    // A company type: its form fields with their labels and choices; without a form, any name.
    let blank = w.designer_type("Catalogue type", None).await;
    let open = approvals::designer::condition_facts(&w.engine(), &w.caller(w.hr), blank.id)
        .await
        .unwrap();
    assert!(open.open_request_facts);
    w.put_form(
        blank.id,
        json!([
            {"field_type": "AMOUNT", "label_ar": "المبلغ", "label_en": "Amount"},
            {"field_type": "LONG_TEXT", "label_ar": "السبب", "label_en": "Reason"},
            {"field_type": "SINGLE_CHOICE", "label_ar": "النوع", "label_en": "Kind",
             "options": [{"label_ar": "سفر", "label_en": "Travel"}, {"label_ar": "تدريب", "label_en": "Training"}]}
        ]),
    )
    .await
    .unwrap();
    let formed = approvals::designer::condition_facts(&w.engine(), &w.caller(w.hr), blank.id)
        .await
        .unwrap();
    assert!(!formed.open_request_facts);
    let of_form: Vec<(&str, Option<&str>, usize)> = formed
        .facts
        .iter()
        .filter(|fact| fact.field_type.is_some())
        .map(|fact| {
            (
                fact.field.as_str(),
                fact.label_en.as_deref(),
                fact.options.len(),
            )
        })
        .collect();
    assert_eq!(
        of_form,
        [
            ("request.f1", Some("Amount"), 0),
            ("request.f3", Some("Kind"), 2)
        ]
    );
}

/// T-0236 slice 6 (A2b): a path can ask for the groups the employee is in, the units above him and
/// the people above him ("has one of" / "has none of"); a group a path names must exist and counts
/// as a use of that group.
#[tokio::test]
async fn a_path_condition_asks_for_groups_units_above_and_the_line_above() {
    let mut w = World::new().await;
    let (drivers, office) = (Uuid::now_v7(), Uuid::now_v7());
    let (branch, region) = (Uuid::now_v7(), Uuid::now_v7());
    let director = Uuid::now_v7();
    w.org
        .groups
        .insert(drivers, [w.employee.membership_id].into());
    w.org.groups.insert(office, [w.other.membership_id].into());
    w.org.facts.insert(
        w.employee.membership_id,
        json!({"org_unit_ids": [branch.to_string(), region.to_string()],
               "manager_ids_above": [Uuid::now_v7().to_string(), director.to_string()]})
        .as_object()
        .cloned()
        .unwrap(),
    );
    w.org.facts.insert(
        w.other.membership_id,
        json!({"org_unit_ids": [], "manager_ids_above": []})
            .as_object()
            .cloned()
            .unwrap(),
    );
    let leave = approvals::config::create_type(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        &RequestTypeInput {
            code: Some("leave".into()),
            name_ar: "إجازة".into(),
            name_en: "Leave".into(),
            module: Some("leave".into()),
            ..RequestTypeInput::default()
        },
    )
    .await
    .unwrap();
    let fallback = w
        .chain(
            leave.id,
            0,
            None,
            vec![role_step("owner", 0, OnTimeout::Escalate)],
        )
        .await;
    let dry = async |w: &World, who: Principal| {
        approvals::designer::dry_run(
            &w.engine(),
            &w.caller(who),
            &DryRunInput {
                request_type_id: leave.id,
                subject_employee_id: None,
                answers: None,
                use_draft: false,
            },
        )
        .await
        .unwrap()
        .chain_id
    };
    // (condition, the employee takes it, the other takes it). Each path goes above the last one.
    let cases = [
        (
            json!({"field": "employee.group_ids", "op": "has_any", "value": [drivers.to_string()]}),
            true,
            false,
        ),
        (
            json!({"field": "employee.org_unit_ids", "op": "has_any", "value": [region.to_string()]}),
            true,
            false,
        ),
        (
            json!({"field": "employee.manager_ids_above", "op": "has_any", "value": [director.to_string()]}),
            true,
            false,
        ),
        // In none of the office group: the driver yes, the office employee no.
        (
            json!({"field": "employee.group_ids", "op": "has_none", "value": [office.to_string()]}),
            true,
            false,
        ),
        // Under nobody of this line: only the one with no line above.
        (
            json!({"field": "employee.manager_ids_above", "op": "has_none", "value": [director.to_string()]}),
            false,
            true,
        ),
    ];
    let mut expected = (Some(fallback), Some(fallback));
    for (i, (condition, employee, other)) in cases.into_iter().enumerate() {
        let priority = 10 + i32::try_from(i).unwrap();
        let chain = w
            .chain(
                leave.id,
                priority,
                Some(condition),
                vec![role_step("hr_admin", 0, OnTimeout::Escalate)],
            )
            .await;
        if employee {
            expected.0 = Some(chain);
        }
        if other {
            expected.1 = Some(chain);
        }
        assert_eq!(dry(&w, w.employee).await, expected.0, "path {priority}");
        assert_eq!(dry(&w, w.other).await, expected.1, "path {priority}");
    }
    // A real request takes the same path as the dry run.
    let sent = w
        .submit_as_module(
            w.employee,
            &SubmitRequest::from(&SubmitInput {
                request_type_code: "leave".into(),
                subject_ref: None,
                entity_ref: Some(Uuid::now_v7()),
                facts: Some(json!({"days": 3})),
            }),
        )
        .await
        .unwrap();
    assert_eq!(Some(sent.chain_id), expected.0);

    // A group that does not exist is refused; so is a list operator on a single value.
    let save = async |w: &World, condition: Value| {
        approvals::config::create_chain(
            &w.engine(),
            &w.caller(w.hr),
            &RequestMeta::default(),
            leave.id,
            &ChainInput {
                after_actions: None,
                name: "refused".into(),
                priority: 99,
                condition: Some(condition),
                steps: vec![role_step("hr_admin", 0, OnTimeout::Escalate)],
                active: true,
            },
        )
        .await
        .unwrap_err()
    };
    let error = save(
        &w,
        json!({"field": "employee.group_ids", "op": "has_any", "value": [Uuid::now_v7().to_string()]}),
    )
    .await;
    assert_eq!(
        codes(&error),
        [("condition".to_owned(), "GROUP_NOT_FOUND".to_owned())]
    );
    let error = save(
        &w,
        json!({"field": "employee.org_unit_id", "op": "has_any", "value": [branch.to_string()]}),
    )
    .await;
    assert_eq!(
        codes(&error),
        [("condition.op".to_owned(), "NOT_FOR_THIS_FACT".to_owned())]
    );
    // Groups are asked by name only (review B1 of #914): the engine reads the membership of the
    // groups a path names, so "in no group at all" would hold for everybody. Refused on save.
    for presence in ["is_set", "is_not_set"] {
        let error = save(&w, json!({"field": "employee.group_ids", "op": presence})).await;
        assert_eq!(
            codes(&error),
            [("condition.op".to_owned(), "NOT_FOR_THIS_FACT".to_owned())]
        );
    }
    // The two org lists are whole, so presence is a fair question there.
    approvals::config::create_chain(
        &w.engine(),
        &w.caller(w.hr),
        &RequestMeta::default(),
        leave.id,
        &ChainInput {
            after_actions: None,
            name: "has a manager".into(),
            priority: 98,
            condition: Some(json!({"field": "employee.manager_ids_above", "op": "is_set"})),
            steps: vec![role_step("hr_admin", 0, OnTimeout::Escalate)],
            active: false,
        },
    )
    .await
    .unwrap();

    // The use of a group: the type whose path names it in a group leaf, once; an id that only
    // stands in another leaf is no use.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let uses = approvals::config::types_with_path_on_group(&mut tx, office)
        .await
        .unwrap();
    assert_eq!(uses.len(), 1);
    assert_eq!((uses[0].id, uses[0].code.as_str()), (leave.id, "leave"));
    for not_a_group in [region, director, Uuid::now_v7()] {
        let none = approvals::config::types_with_path_on_group(&mut tx, not_a_group)
            .await
            .unwrap();
        assert!(none.is_empty());
    }
}

/// T-0298: a form that asks for an amount carries money too; one without is decided with others.
#[tokio::test]
async fn a_form_with_an_amount_is_not_decided_in_a_list() {
    let w = World::new().await;
    let mut codes = Vec::new();
    for (name, template) in [
        ("Expense", RequestTemplate::ExpenseClaim),
        ("Plain", RequestTemplate::GeneralHr),
    ] {
        let kind = w.designer_type(name, Some(template)).await;
        w.publish(kind.id).await;
        codes.push(kind.code);
    }
    let amount = json!({"f1": "o1", "f2": 50_000, "f3": "2026-12-13", "f4": "x"});
    let plain = json!({"f1": "o1", "f2": "x"});
    let mut decided = Vec::new();
    for (code, answers) in codes.iter().zip([amount, plain]) {
        let request = w.submit(w.employee, code, None, answers).await.unwrap();
        let input = approvals::bulk::BulkDecisionInput {
            decision: approvals::bulk::BulkDecision::Approve,
            requests: vec![approvals::bulk::BulkDecisionRequest {
                request_id: request.id,
                activation: request.activation,
            }],
            comment: None,
        };
        // Whoever it waits for: the manager, or the role of the first step.
        let decider = if request.assignee_membership_id == Some(w.manager.membership_id) {
            w.manager
        } else {
            w.hr
        };
        let meta = RequestMeta::default();
        let result = approvals::bulk::decide(&w.engine(), &w.caller(decider), &meta, &input)
            .await
            .unwrap();
        decided.push(result.items[0].code.clone());
    }
    assert_eq!(decided, [Some("CARRIES_MONEY".to_owned()), None]);
}
