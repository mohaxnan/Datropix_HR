//! T-0211 S1: contract end and probation end, decided by a person, on PostgreSQL (TestDb, RLS,
//! real roles): one list (late rows on top, then the soonest; the window of D1 / D2), the probation
//! end moved by the days of R-PR-09, the manager's opinion, each decision kind (CONFIRM, EXTEND only
//! into a named period, END only during probation, RENEW making the next contract with the service
//! continued, NOT_RENEW), and another company that sees nothing and gets 404. Synthetic data only.
//! Dates are relative to today (the server's Saudi date).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{Days, NaiveDate};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, Money, TenantContext};
use people::Ctx;
use people::contract_reviews::{
    self, ContractDecisionInput, ContractEndTerms, LegalEffect, RenewalInput, ReviewDecision,
    ReviewOpinionInput, ReviewSubject,
};
use people::contracts::{self, ContractInput, ContractType};
use people::probation::{PauseDays, PauseFuture, ProbationCalendar, ProbationPause};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;

/// Two pause days (Eid al-Fitr) at fixed dates, for every employee.
struct TwoEidDays(Vec<NaiveDate>);

impl ProbationCalendar for TwoEidDays {
    fn pause_days<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _employees: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> PauseFuture<'a> {
        let mut days = PauseDays::default();
        for day in &self.0 {
            days.holidays.insert(*day, ProbationPause::EidAlFitr);
        }
        Box::pin(async move { Ok(days) })
    }
}

struct World {
    db: TestDb,
    tenant: TenantContext,
    hr: Principal,
    entity: Uuid,
    today: NaiveDate,
    calendar: TwoEidDays,
}

fn plus(day: NaiveDate, days: i64) -> NaiveDate {
    if days >= 0 {
        day.checked_add_days(Days::new(days.unsigned_abs()))
            .unwrap()
    } else {
        day.checked_sub_days(Days::new(days.unsigned_abs()))
            .unwrap()
    }
}

impl World {
    async fn new() -> World {
        let db = TestDb::create().await;
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        let entity = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
        )
        .bind(tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let today: NaiveDate =
            sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Riyadh')::date")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        tx.commit().await.unwrap();
        World {
            db,
            tenant,
            hr,
            entity,
            today,
            calendar: TwoEidDays(Vec::new()),
        }
    }

    fn day(&self, offset: i64) -> NaiveDate {
        plus(self.today, offset)
    }

    /// An ACTIVE employee (hired on `start`) with one contract.
    async fn person(
        &self,
        code: &str,
        nationality: &str,
        start: NaiveDate,
        end: Option<NaiveDate>,
        probation_end: Option<NaiveDate>,
    ) -> (Uuid, Uuid) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let employee: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', $3, 'MALE', $4, $5) RETURNING id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(code)
        .bind(nationality)
        .bind(start)
        .bind(self.entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let contract: Uuid = sqlx::query_scalar(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, probation_end_date, \
             weekly_hours, basic_salary, housing_allowance, other_allowances) \
             VALUES ($1, $2, $3, $4, $5, $6, 48, 600000, 150000, 0) RETURNING id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(employee)
        .bind(if end.is_some() { "FIXED" } else { "INDEFINITE" })
        .bind(start)
        .bind(end)
        .bind(probation_end)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (employee, contract)
    }

    async fn list(&self) -> contract_reviews::ContractReviewList {
        let caller = caller(self.hr);
        contract_reviews::list(&ctx(&self.db, &caller), &self.calendar, None)
            .await
            .unwrap()
    }

    async fn decide_as(
        &self,
        by: Principal,
        input: &ContractDecisionInput,
    ) -> Result<contract_reviews::ContractDecision, AppError> {
        let caller = caller(by);
        contract_reviews::decide(
            &ctx(&self.db, &caller),
            &self.calendar,
            &meta(),
            input,
            None,
        )
        .await
    }

    async fn decide(
        &self,
        input: &ContractDecisionInput,
    ) -> Result<contract_reviews::ContractDecision, AppError> {
        self.decide_as(self.hr, input).await
    }

    async fn scalar_i64(&self, sql: &'static str, id: Uuid) -> i64 {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let value: i64 = sqlx::query_scalar(sql)
            .bind(self.tenant.tenant_id.as_uuid())
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        value
    }
}

fn caller(principal: Principal) -> Caller<'static> {
    Caller {
        principal,
        access: &ACCESS,
    }
}

fn ctx<'a>(db: &'a TestDb, caller: &'a Caller<'a>) -> Ctx<'a> {
    Ctx {
        database: db.app_user(),
        keyring: None,
        caller,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

fn decision(
    employee: Uuid,
    contract: Uuid,
    subject: ReviewSubject,
    decision: ReviewDecision,
) -> ContractDecisionInput {
    ContractDecisionInput {
        employee_id: employee,
        contract_id: contract,
        subject,
        decision,
        reason: "Synthetic reason".to_owned(),
        last_working_day: None,
        renewal: None,
    }
}

fn field_code(error: &AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect()
}

#[tokio::test]
async fn one_list_late_rows_on_top_moved_days_and_the_window() {
    let mut w = World::new().await;
    // P1: 90 days of probation ending (plain) in 3 days; two Eid days inside move it to 5 days.
    let p1_start = w.day(3 - 89);
    w.calendar = TwoEidDays(vec![w.day(-10), w.day(-9)]);
    let (p1, _) = w.person("P1", "SAU", p1_start, None, Some(w.day(3))).await;
    // L1: a Saudi one-year contract, no renewal clause, ended 10 days ago (TC-CT-04).
    let (l1, _) = w
        .person("L1", "SAU", w.day(-375), Some(w.day(-10)), None)
        .await;
    // C1: ends in 40 days. C2: ends in 200 days (outside D1). P2: probation ended 200 days ago and
    // nobody decided: it stays on the list, the oldest late row on top (D5).
    let (c1, _) = w
        .person("C1", "IND", w.day(-325), Some(w.day(40)), None)
        .await;
    w.person("C2", "SAU", w.day(-100), Some(w.day(200)), None)
        .await;
    let (p2, _) = w
        .person("P2", "SAU", w.day(-289), None, Some(w.day(-200)))
        .await;

    let list = w.list().await;
    assert_eq!(list.as_of.as_naive(), w.today);
    let order: Vec<(Uuid, ReviewSubject)> = list
        .items
        .iter()
        .map(|r| (r.employee_id, r.subject))
        .collect();
    assert_eq!(
        order,
        [
            (p2, ReviewSubject::ProbationEnd),
            (l1, ReviewSubject::ContractEnd),
            (p1, ReviewSubject::ProbationEnd),
            (c1, ReviewSubject::ContractEnd),
        ]
    );
    let oldest = &list.items[0];
    assert!(oldest.late && oldest.days_left == -200);
    let late = &list.items[1];
    assert!(late.late && late.days_left == -10);
    assert_eq!(late.legal_effect, Some(LegalEffect::OpenEndedIfWorkGoesOn));
    assert_eq!(late.legal_rule.as_deref(), Some("R-CT-04"));
    let probation = &list.items[2];
    assert_eq!(probation.plain_due_date.as_naive(), w.day(3));
    assert_eq!(probation.due_date.as_naive(), w.day(5));
    assert_eq!(probation.days_left, 5);
    assert_eq!(probation.moved_days.len(), 2);
    assert!(
        probation
            .moved_days
            .iter()
            .all(|m| m.reason == ProbationPause::EidAlFitr)
    );
    assert_eq!(
        probation.offered,
        [ReviewDecision::Confirm, ReviewDecision::End],
        "one period named: no EXTEND (D6)"
    );
    // A non-Saudi contract is never marked (R-CT-05).
    assert!(!list.items[3].may_become_open_ended && !list.items[3].saudi);
    w.db.drop_database().await;
}

#[tokio::test]
async fn confirm_and_the_manager_opinion() {
    let w = World::new().await;
    let (p1, contract) = w
        .person("P1", "SAU", w.day(-80), None, Some(w.day(9)))
        .await;
    let caller = caller(w.hr);
    let row = contract_reviews::record_opinion(
        &ctx(&w.db, &caller),
        &w.calendar,
        &meta(),
        &ReviewOpinionInput {
            employee_id: p1,
            contract_id: contract,
            subject: ReviewSubject::ProbationEnd,
            opinion: ReviewDecision::Confirm,
            note: Some("Synthetic note".to_owned()),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        row.opinion.as_ref().map(|o| o.opinion),
        Some(ReviewDecision::Confirm)
    );
    // An opinion that does not fit the subject.
    let wrong = contract_reviews::record_opinion(
        &ctx(&w.db, &caller),
        &w.calendar,
        &meta(),
        &ReviewOpinionInput {
            employee_id: p1,
            contract_id: contract,
            subject: ReviewSubject::ProbationEnd,
            opinion: ReviewDecision::Renew,
            note: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(wrong.code, ErrorCode::ValidationFailed);
    let listed = w.list().await;
    assert_eq!(
        listed.items[0]
            .opinion
            .as_ref()
            .and_then(|o| o.note.clone())
            .as_deref(),
        Some("Synthetic note")
    );

    let done = w
        .decide(&decision(
            p1,
            contract,
            ReviewSubject::ProbationEnd,
            ReviewDecision::Confirm,
        ))
        .await
        .unwrap();
    assert_eq!(done.decision, ReviewDecision::Confirm);
    assert_eq!(done.decided_on.as_naive(), w.today);
    assert!(w.list().await.items.is_empty(), "decided: off the list");
    // The paper's line in the employment history and one audit row.
    assert_eq!(
        w.scalar_i64(
            "SELECT count(*) FROM employment_events WHERE tenant_id = $1 AND id = $2",
            done.history_event_id
        )
        .await,
        1
    );
    assert_eq!(
        w.scalar_i64(
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND entity_id = $2 \
             AND action = 'people.contract_review.decide'",
            done.id
        )
        .await,
        1
    );
    // Decided once: a second decision finds nothing open.
    let again = w
        .decide(&decision(
            p1,
            contract,
            ReviewSubject::ProbationEnd,
            ReviewDecision::End,
        ))
        .await
        .unwrap_err();
    assert_eq!(again.code, ErrorCode::Conflict);
    w.db.drop_database().await;
}

/// TC-PR-05, TC-PR-06: EXTEND only into a period named at signing; never above 180 days.
#[tokio::test]
async fn extend_only_into_a_named_period() {
    let w = World::new().await;
    let start = w.day(-80);
    let (p1, contract) = w
        .person("P1", "SAU", start, None, Some(plus(start, 89)))
        .await;
    let extend = decision(
        p1,
        contract,
        ReviewSubject::ProbationEnd,
        ReviewDecision::Extend,
    );
    // TC-PR-05: no further period named.
    let refused = w.decide(&extend).await.unwrap_err();
    assert_eq!(
        field_code(&refused),
        [("decision".to_owned(), "NO_NEXT_PERIOD".to_owned())]
    );
    // Above 180 days in total, or a first period that is not the contract's: refused.
    let caller = caller(w.hr);
    let set = |periods: Vec<i32>| ContractEndTerms {
        probation_periods: Some(periods),
        renewal_clause_months: None,
    };
    let too_long = contract_reviews::set_end_terms(
        &ctx(&w.db, &caller),
        &meta(),
        p1,
        contract,
        &set(vec![90, 100]),
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_code(&too_long),
        [("probation_periods".to_owned(), "TOO_LONG".to_owned())]
    );
    contract_reviews::set_end_terms(
        &ctx(&w.db, &caller),
        &meta(),
        p1,
        contract,
        &set(vec![90, 60]),
    )
    .await
    .unwrap();
    // TC-PR-06: allowed; the new end = start + 150 days - 1 (no day moves it here).
    let extended = w.decide(&extend).await.unwrap();
    assert_eq!(
        extended.new_probation_end_date.map(|d| d.as_naive()),
        Some(plus(start, 149))
    );
    // R1: the contract itself carries the new end, keeps its named periods, one audit line.
    assert_eq!(
        w.scalar_i64(
            "SELECT (probation_end_date - DATE '2000-01-01')::bigint FROM contracts \
             WHERE tenant_id = $1 AND id = $2",
            contract
        )
        .await,
        (plus(start, 149) - NaiveDate::from_ymd_opt(2000, 1, 1).unwrap()).num_days()
    );
    assert_eq!(
        w.scalar_i64(
            "SELECT count(*) FROM contracts WHERE tenant_id = $1 AND id = $2 \
             AND probation_periods = '{90,60}'::integer[]",
            contract
        )
        .await,
        1
    );
    assert_eq!(
        w.scalar_i64(
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND entity_id = $2 \
             AND action = 'people.contract.update'",
            contract
        )
        .await,
        1
    );
    let list = w.list().await;
    assert!(
        list.items.is_empty(),
        "the second period ends in more than 30 days"
    );
    let wide = contract_reviews::list(&ctx(&w.db, &caller), &w.calendar, Some(120))
        .await
        .unwrap();
    assert_eq!(wide.items.len(), 1);
    assert_eq!(wide.items[0].stage, 1);
    assert_eq!(wide.items[0].due_date.as_naive(), plus(start, 149));
    assert!(!wide.items[0].offered.contains(&ReviewDecision::Extend));
    // The periods are fixed now that a probation decision is recorded.
    let locked = contract_reviews::set_end_terms(
        &ctx(&w.db, &caller),
        &meta(),
        p1,
        contract,
        &set(vec![90, 30]),
    )
    .await
    .unwrap_err();
    assert_eq!(locked.code, ErrorCode::Conflict);
    w.db.drop_database().await;
}

/// END only while the probation lasts (R-PR-10); the exit case port is empty here.
#[tokio::test]
async fn end_only_during_probation() {
    let w = World::new().await;
    let (during, c1) = w
        .person("P1", "SAU", w.day(-60), None, Some(w.day(29)))
        .await;
    let (after, c2) = w
        .person("P2", "SAU", w.day(-100), None, Some(w.day(-11)))
        .await;
    let mut end = decision(during, c1, ReviewSubject::ProbationEnd, ReviewDecision::End);
    end.last_working_day = Some(CivilDate::from_naive(w.day(40)));
    let beyond = w.decide(&end).await.unwrap_err();
    assert_eq!(
        field_code(&beyond),
        [("last_working_day".to_owned(), "PROBATION_OVER".to_owned())]
    );
    end.last_working_day = None;
    let ended = w.decide(&end).await.unwrap();
    assert_eq!(ended.last_working_day.map(|d| d.as_naive()), Some(w.today));
    assert_eq!(ended.exit_case_id, None);
    let late = w
        .decide(&decision(
            after,
            c2,
            ReviewSubject::ProbationEnd,
            ReviewDecision::End,
        ))
        .await
        .unwrap_err();
    assert_eq!(
        field_code(&late),
        [("decision".to_owned(), "PROBATION_OVER".to_owned())]
    );
    w.db.drop_database().await;
}

/// RENEW makes the next contract: it starts the day after the end, keeps the pay, has no
/// probation, continues the row of renewals; the hire date is never touched (R-CT-08, R-PR-12).
/// NOT_RENEW records the last working day.
#[tokio::test]
async fn renew_continues_the_service_and_not_renew_records_the_last_day() {
    let w = World::new().await;
    let start = w.day(-325);
    let (c1, contract) = w.person("C1", "SAU", start, Some(w.day(40)), None).await;
    let mut renew = decision(
        c1,
        contract,
        ReviewSubject::ContractEnd,
        ReviewDecision::Renew,
    );
    let missing = w.decide(&renew).await.unwrap_err();
    assert_eq!(
        field_code(&missing),
        [("renewal".to_owned(), "REQUIRED".to_owned())]
    );
    renew.renewal = Some(RenewalInput::default());
    let renewed = w.decide(&renew).await.unwrap();
    let next = renewed.next_contract.clone().unwrap();
    assert_eq!(next.start_date.as_naive(), w.day(41));
    assert_eq!(
        next.end_date.map(|d| d.as_naive()),
        Some(plus(w.day(41), 365))
    );
    assert_eq!(next.probation_end_date, None);
    assert_eq!(next.basic_salary.halalas(), 600_000);
    assert_eq!(renewed.history_event_id, next.history_event_id.unwrap());
    assert_eq!(
        w.scalar_i64(
            "SELECT renewal_no::bigint FROM contracts WHERE tenant_id = $1 AND id = $2",
            next.id
        )
        .await,
        1
    );
    assert_eq!(
        w.scalar_i64(
            "SELECT count(*) FROM contracts WHERE tenant_id = $1 AND id = $2 \
             AND renewed_from_contract_id IS NOT NULL",
            next.id
        )
        .await,
        1
    );
    // The hire date stays the first day of service.
    assert_eq!(
        w.scalar_i64(
            "SELECT (hire_date - DATE '2000-01-01')::bigint FROM employees WHERE tenant_id = $1 AND id = $2",
            c1
        )
        .await,
        (start - NaiveDate::from_ymd_opt(2000, 1, 1).unwrap()).num_days()
    );
    assert!(
        w.list().await.items.is_empty(),
        "the new end is a year away"
    );

    // NOT_RENEW of a late Saudi contract: the last working day is today.
    let (l1, late) = w
        .person("L1", "SAU", w.day(-375), Some(w.day(-10)), None)
        .await;
    let stop = w
        .decide(&decision(
            l1,
            late,
            ReviewSubject::ContractEnd,
            ReviewDecision::NotRenew,
        ))
        .await
        .unwrap();
    assert_eq!(stop.last_working_day.map(|d| d.as_naive()), Some(w.today));
    assert!(stop.next_contract.is_none());
    assert!(!stop.early_end);
    // A non-Saudi is renewed fixed-term only (R-CT-05).
    let (n1, foreign) = w
        .person("N1", "IND", w.day(-300), Some(w.day(60)), None)
        .await;
    let mut open = decision(
        n1,
        foreign,
        ReviewSubject::ContractEnd,
        ReviewDecision::Renew,
    );
    open.renewal = Some(RenewalInput {
        contract_type: Some(people::contracts::ContractType::Indefinite),
        ..RenewalInput::default()
    });
    let refused = w.decide(&open).await.unwrap_err();
    assert_eq!(
        field_code(&refused),
        [(
            "renewal.contract_type".to_owned(),
            "NON_SAUDI_FIXED_ONLY".to_owned()
        )]
    );
    w.db.drop_database().await;
}

/// NOT_RENEW (ux771-1): while the end date has not passed, the last working day is capped at it
/// (work after the end renews the contract or makes it open-ended, R-CT-04 / R-CT-06); a day
/// before it is an early end (Art. 77). Once the end has passed, there is no cap.
#[tokio::test]
async fn not_renew_last_day_is_capped_at_the_end_while_it_lasts() {
    let w = World::new().await;
    let (f1, future) = w
        .person("F1", "SAU", w.day(-325), Some(w.day(40)), None)
        .await;
    let mut stop = decision(
        f1,
        future,
        ReviewSubject::ContractEnd,
        ReviewDecision::NotRenew,
    );
    stop.last_working_day = Some(CivilDate::from_naive(w.day(41)));
    let after = w.decide(&stop).await.unwrap_err();
    assert_eq!(
        field_code(&after),
        [(
            "last_working_day".to_owned(),
            "LAST_DAY_AFTER_END".to_owned()
        )]
    );
    stop.last_working_day = Some(CivilDate::from_naive(w.day(20)));
    let early = w.decide(&stop).await.unwrap();
    assert_eq!(
        early.last_working_day.map(|d| d.as_naive()),
        Some(w.day(20))
    );
    assert!(early.early_end);

    // On the end date itself: not early.
    let (e1, on_end) = w
        .person("E1", "SAU", w.day(-325), Some(w.day(40)), None)
        .await;
    let mut exact = decision(
        e1,
        on_end,
        ReviewSubject::ContractEnd,
        ReviewDecision::NotRenew,
    );
    exact.last_working_day = Some(CivilDate::from_naive(w.day(40)));
    let exact = w.decide(&exact).await.unwrap();
    assert_eq!(
        exact.last_working_day.map(|d| d.as_naive()),
        Some(w.day(40))
    );
    assert!(!exact.early_end);

    // The end passed: a later day is not capped (the late rules apply).
    let (l1, late) = w
        .person("L1", "SAU", w.day(-375), Some(w.day(-10)), None)
        .await;
    let mut late_stop = decision(
        l1,
        late,
        ReviewSubject::ContractEnd,
        ReviewDecision::NotRenew,
    );
    late_stop.last_working_day = Some(CivilDate::from_naive(w.day(5)));
    let late_stop = w.decide(&late_stop).await.unwrap();
    assert_eq!(
        late_stop.last_working_day.map(|d| d.as_naive()),
        Some(w.day(5))
    );
    assert!(!late_stop.early_end);
    w.db.drop_database().await;
}

/// R-CT-05 (q747-9): a non-Saudi's contract is never open-ended, neither created nor changed so.
#[tokio::test]
async fn a_non_saudi_contract_is_never_open_ended() {
    let w = World::new().await;
    let start = w.day(-30);
    let (worker, contract) = w.person("N1", "IND", start, Some(w.day(335)), None).await;
    let caller = caller(w.hr);
    let open_ended = ContractInput {
        contract_type: ContractType::Indefinite,
        start_date: CivilDate::from_naive(start),
        end_date: None,
        probation_end_date: None,
        weekly_hours: 48,
        basic_salary: Money::from_halalas(500_000),
        housing_allowance: Money::from_halalas(0),
        other_allowances: Money::from_halalas(0),
        employment_kind: None,
        work_days_per_week: None,
        eos_applies: None,
    };
    let created = contracts::create(&ctx(&w.db, &caller), &meta(), worker, &open_ended)
        .await
        .unwrap_err();
    assert_eq!(
        field_code(&created),
        [(
            "contract_type".to_owned(),
            "NON_SAUDI_FIXED_ONLY".to_owned()
        )]
    );
    let changed = contracts::update(&ctx(&w.db, &caller), &meta(), worker, contract, &open_ended)
        .await
        .unwrap_err();
    assert_eq!(
        field_code(&changed),
        [(
            "contract_type".to_owned(),
            "NON_SAUDI_FIXED_ONLY".to_owned()
        )]
    );
    w.db.drop_database().await;
}

/// Another company sees none of our rows and gets 404 for our people and contracts.
#[tokio::test]
async fn another_company_sees_nothing() {
    let w = World::new().await;
    let (p1, contract) = w
        .person("P1", "SAU", w.day(-80), None, Some(w.day(9)))
        .await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let caller = caller(stranger);
    let theirs = contract_reviews::list(&ctx(&w.db, &caller), &w.calendar, None)
        .await
        .unwrap();
    assert!(theirs.items.is_empty());
    let refused = w
        .decide_as(
            stranger,
            &decision(
                p1,
                contract,
                ReviewSubject::ProbationEnd,
                ReviewDecision::Confirm,
            ),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);
    let terms = contract_reviews::end_terms(&ctx(&w.db, &caller), p1, contract)
        .await
        .unwrap_err();
    assert_eq!(terms.code, ErrorCode::NotFound);
    // Ours is untouched.
    assert_eq!(w.list().await.items.len(), 1);
    w.db.drop_database().await;
}
