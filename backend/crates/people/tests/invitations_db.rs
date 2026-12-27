//! T-0264 S4: the invitation tracker on a real PostgreSQL (TestDb, RLS, real roles) with a synthetic
//! key. Each counter equals its filtered list; the pages walk drafts then employees without a gap
//! or a repeat; org unit and work location filters; inactive employees are never listed; a reader
//! of one unit sees, counts and acts on his people only and no draft; another company's ids and
//! out-of-reach ids are answered like unknown ones; every bulk action names what it skips. Where
//! an invitation stands is handed in as facts here (the api reads them from the identity module:
//! bins/api tests/invitations_api.rs). Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeDelta, Utc};
use db::testing::{TestDb, owner_tenant_tx};
use kernel::{ErrorCode, PageRequest, Pii, TenantContext, Timestamp};
use people::Ctx;
use people::drafts::{self, EmployeeDraftData};
use people::invitations::{
    self, InvitationAction, InvitationCounts, InvitationFilter, InvitationKind, InvitationPage,
    InvitationRow, InvitationStanding, InvitationState, InvitationStep, InvitationSubject,
    InvitationTarget, InviteFact, skip,
};
use people::prehire::{self, PrehireInviteInput, PrehireSection};
use secrets::{Keyring, LocalKek};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;

const STATES: [InvitationState; 4] = [
    InvitationState::NeverInvited,
    InvitationState::Waiting,
    InvitationState::Accepted,
    InvitationState::Expired,
];

/// One company: units company ← warehouse, office; one work location; eight employees and two
/// drafts whose invitations stand differently.
struct World {
    db: TestDb,
    keyring: Keyring,
    tenant: TenantContext,
    hr: Principal,
    company: Uuid,
    warehouse: Uuid,
    site: Uuid,
    /// E-001, warehouse, at the site: a work e-mail, never invited.
    never: Uuid,
    /// E-002, warehouse: an open invitation.
    waiting: Uuid,
    /// E-003, office: an invitation that ran out.
    expired: Uuid,
    /// E-004, office: linked to a user.
    linked: Uuid,
    /// E-005, office: the invitation was accepted, no user linked yet.
    accepted: Uuid,
    /// E-006, office: no work e-mail, a personal one on file.
    no_work_email: Uuid,
    /// E-007, office: INACTIVE, with an open invitation.
    inactive: Uuid,
    /// E-008, warehouse: the invitation was cancelled.
    cancelled: Uuid,
    /// A draft never sent to its person.
    draft_new: Uuid,
    /// A draft of the warehouse with an open pre-hire invitation.
    draft_waiting: Uuid,
    facts: Vec<InviteFact>,
    invite_ids: HashMap<&'static str, Uuid>,
}

fn fact(kind: InvitationKind, email: &str, standing: InvitationStanding) -> InviteFact {
    let now = Utc::now();
    InviteFact {
        id: Uuid::now_v7(),
        kind,
        email: Pii::new(email.to_owned()),
        prehire_space_id: None,
        standing,
        sent_at: Timestamp::from(now - TimeDelta::hours(1)),
        expires_at: Timestamp::from(now + TimeDelta::hours(47)),
    }
}

impl World {
    async fn new() -> World {
        let db = TestDb::create().await;
        let keyring = Keyring::new(Arc::new(LocalKek::for_tests(7)));
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
        let user =
            member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Employee).await;
        let t = *tenant.tenant_id.as_uuid();
        let mut tx = owner_tenant_tx(db.migrator(), &tenant).await.unwrap();
        let entity: Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Entity') RETURNING id",
        )
        .bind(t)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let mut units = Vec::new();
        for (name, parent) in [
            ("Company", None),
            ("Warehouse", Some(0)),
            ("Office", Some(0)),
        ] {
            let parent: Option<Uuid> = parent.map(|at: usize| units[at]);
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO org_units (tenant_id, name_ar, name_en, parent_id) VALUES ($1, 'وحدة', $2, $3) RETURNING id",
            )
            .bind(t)
            .bind(name)
            .bind(parent)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            units.push(id);
        }
        let (company, warehouse, office) = (units[0], units[1], units[2]);
        let site: Uuid = sqlx::query_scalar(
            "INSERT INTO work_locations (tenant_id, name_ar, name_en) VALUES ($1, 'موقع', 'Site') RETURNING id",
        )
        .bind(t)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let mut people = Vec::new();
        for (code, unit, email, status) in [
            ("E-001", warehouse, Some("never@example.test"), "ACTIVE"),
            ("E-002", warehouse, Some("waiting@example.test"), "ACTIVE"),
            ("E-003", office, Some("expired@example.test"), "ACTIVE"),
            ("E-004", office, Some("linked@example.test"), "ACTIVE"),
            ("E-005", office, Some("accepted@example.test"), "ACTIVE"),
            ("E-006", office, None, "ACTIVE"),
            ("E-007", office, Some("inactive@example.test"), "INACTIVE"),
            ("E-008", warehouse, Some("cancelled@example.test"), "ACTIVE"),
        ] {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                   family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id, status, end_date, \
                   work_email) \
                 VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', $2, 'SAU', 'MALE', DATE '2024-01-01', $3, $4, $5, \
                   CASE WHEN $5 = 'INACTIVE' THEN DATE '2025-01-01' END, $6) RETURNING id",
            )
            .bind(t)
            .bind(code)
            .bind(entity)
            .bind(unit)
            .bind(status)
            .bind(email)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            people.push(id);
        }
        sqlx::query("UPDATE employees SET work_location_id = $2 WHERE id = $1")
            .bind(people[0])
            .bind(site)
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
            .bind(people[3])
            .bind(user.membership_id)
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO employee_private_details (tenant_id, employee_id, personal_email_enc) \
             VALUES ($1, $2, decode(repeat('ab', 40), 'hex'))",
        )
        .bind(t)
        .bind(people[5])
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut world = World {
            db,
            keyring,
            tenant,
            hr,
            company,
            warehouse,
            site,
            never: people[0],
            waiting: people[1],
            expired: people[2],
            linked: people[3],
            accepted: people[4],
            no_work_email: people[5],
            inactive: people[6],
            cancelled: people[7],
            draft_new: Uuid::nil(),
            draft_waiting: Uuid::nil(),
            facts: Vec::new(),
            invite_ids: HashMap::new(),
        };
        let (draft_new, draft_waiting, space) = world.drafts().await;
        world.draft_new = draft_new;
        world.draft_waiting = draft_waiting;
        let member = InvitationKind::Member;
        for (name, email, standing) in [
            (
                "waiting",
                "waiting@example.test",
                InvitationStanding::Pending,
            ),
            (
                "expired",
                "expired@example.test",
                InvitationStanding::Expired,
            ),
            (
                "accepted",
                "accepted@example.test",
                InvitationStanding::Accepted,
            ),
            (
                "inactive",
                "inactive@example.test",
                InvitationStanding::Pending,
            ),
            (
                "cancelled",
                "cancelled@example.test",
                InvitationStanding::Revoked,
            ),
            // Somebody who is no employee: it never shows.
            (
                "stranger",
                "stranger@example.test",
                InvitationStanding::Pending,
            ),
        ] {
            let fact = fact(member, email, standing);
            world.invite_ids.insert(name, fact.id);
            world.facts.push(fact);
        }
        let mut prehire = fact(
            InvitationKind::Prehire,
            "new-hire@example.test",
            InvitationStanding::Pending,
        );
        prehire.prehire_space_id = Some(space);
        world.facts.push(prehire);
        world
    }

    /// Two drafts; the second one, of the warehouse, has an open pre-hire space.
    async fn drafts(&self) -> (Uuid, Uuid, Uuid) {
        let caller = Caller {
            principal: self.hr,
            access: &ACCESS,
        };
        let ctx = Ctx {
            database: self.db.app_user(),
            keyring: Some(&self.keyring),
            caller: &caller,
        };
        let meta = RequestMeta::default();
        let data = |code: &str, unit: Option<Uuid>| EmployeeDraftData {
            employee_code: Some(code.into()),
            first_name_ar: Some("موظف".into()),
            family_name_ar: Some("جديد".into()),
            first_name_en: Some("New".into()),
            family_name_en: Some("Hire".into()),
            org_unit_id: unit,
            ..EmployeeDraftData::default()
        };
        let waiting = drafts::create(&ctx, &meta, &data("D-002", Some(self.warehouse)))
            .await
            .unwrap();
        let input = PrehireInviteInput {
            email: "unused-here@example.test".into(),
            sections: vec![PrehireSection::Personal],
        };
        let (tx, space) = prehire::invite(&ctx, &meta, waiting.id, &input)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        // Saved last, so listed first.
        let new = drafts::create(&ctx, &meta, &data("D-001", None))
            .await
            .unwrap();
        (new.id, waiting.id, space.id)
    }

    async fn page(
        &self,
        who: Principal,
        filter: &InvitationFilter,
        page: &PageRequest,
    ) -> InvitationPage {
        let caller = Caller {
            principal: who,
            access: &ACCESS,
        };
        let ctx = Ctx {
            database: self.db.app_user(),
            keyring: Some(&self.keyring),
            caller: &caller,
        };
        let (mut tx, reader) = invitations::open(&ctx).await.unwrap();
        let found = invitations::list(&mut tx, &ctx, &reader, &self.facts, filter, page)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        found
    }

    /// Every row the filter finds, read in pages of `limit`.
    async fn all(
        &self,
        who: Principal,
        filter: &InvitationFilter,
        limit: u32,
    ) -> Vec<InvitationRow> {
        let mut rows = Vec::new();
        let mut cursor = None;
        loop {
            let request = PageRequest::new(Some(limit), cursor).unwrap();
            let page = self.page(who, filter, &request).await;
            assert!(page.items.len() <= usize::try_from(limit).unwrap());
            rows.extend(page.items);
            match page.page.next_cursor() {
                Some(next) => cursor = Some(next.to_owned()),
                None => return rows,
            }
        }
    }

    async fn counts(&self, who: Principal, filter: &InvitationFilter) -> InvitationCounts {
        let caller = Caller {
            principal: who,
            access: &ACCESS,
        };
        let ctx = Ctx {
            database: self.db.app_user(),
            keyring: Some(&self.keyring),
            caller: &caller,
        };
        let (mut tx, reader) = invitations::open(&ctx).await.unwrap();
        let counts = invitations::counts(&mut tx, &ctx, &reader, &self.facts, filter)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        counts
    }

    async fn targets(
        &self,
        who: Principal,
        action: InvitationAction,
        ids: &[Uuid],
    ) -> Result<Vec<InvitationTarget>, kernel::AppError> {
        let caller = Caller {
            principal: who,
            access: &ACCESS,
        };
        let ctx = Ctx {
            database: self.db.app_user(),
            keyring: Some(&self.keyring),
            caller: &caller,
        };
        let (mut tx, reader) = invitations::open(&ctx).await?;
        let targets =
            invitations::targets(&mut tx, &ctx, &reader, &self.facts, action, ids).await?;
        tx.commit().await?;
        Ok(targets)
    }
}

fn of_state(state: InvitationState) -> InvitationFilter {
    InvitationFilter {
        state: Some(state),
        ..InvitationFilter::default()
    }
}

fn count_of(counts: &InvitationCounts, state: InvitationState) -> i64 {
    match state {
        InvitationState::NeverInvited => counts.never_invited,
        InvitationState::Waiting => counts.waiting,
        InvitationState::Accepted => counts.accepted,
        InvitationState::Expired => counts.expired,
    }
}

fn ids(rows: &[InvitationRow]) -> Vec<Uuid> {
    rows.iter().map(|row| row.id).collect()
}

#[tokio::test]
async fn every_counter_equals_its_filtered_list() {
    let w = World::new().await;
    let counts = w.counts(w.hr, &InvitationFilter::default()).await;
    assert!(!counts.limited);
    // Drafts first (last saved first), then employees by code; the inactive one and the stranger never.
    assert_eq!(
        ids(&w
            .all(w.hr, &of_state(InvitationState::NeverInvited), 50)
            .await),
        [w.draft_new, w.never, w.no_work_email, w.cancelled]
    );
    assert_eq!(
        ids(&w.all(w.hr, &of_state(InvitationState::Waiting), 50).await),
        [w.draft_waiting, w.waiting]
    );
    assert_eq!(
        ids(&w.all(w.hr, &of_state(InvitationState::Accepted), 50).await),
        [w.linked, w.accepted]
    );
    assert_eq!(
        ids(&w.all(w.hr, &of_state(InvitationState::Expired), 50).await),
        [w.expired]
    );
    for state in STATES {
        for limit in [1, 2, 50] {
            let rows = w.all(w.hr, &of_state(state), limit).await;
            assert!(rows.iter().all(|row| row.state == state));
            assert_eq!(
                i64::try_from(rows.len()).unwrap(),
                count_of(&counts, state),
                "{state:?} in pages of {limit}"
            );
        }
    }
    // Without a state: everybody who has not accepted, each once, whatever the page size.
    let expected = [
        w.draft_new,
        w.draft_waiting,
        w.never,
        w.waiting,
        w.expired,
        w.no_work_email,
        w.cancelled,
    ];
    for limit in [1, 2, 3, 50] {
        assert_eq!(
            ids(&w.all(w.hr, &InvitationFilter::default(), limit).await),
            expected,
            "pages of {limit}"
        );
    }
    assert_eq!(
        counts.never_invited + counts.waiting + counts.expired,
        i64::try_from(expected.len()).unwrap()
    );
}

#[tokio::test]
async fn rows_say_what_the_screen_needs_and_no_personal_address() {
    let w = World::new().await;
    let everybody = w.all(w.hr, &InvitationFilter::default(), 50).await;
    let accepted = w.all(w.hr, &of_state(InvitationState::Accepted), 50).await;
    let row = |id: Uuid| {
        everybody
            .iter()
            .chain(&accepted)
            .find(|row| row.id == id)
            .unwrap()
    };
    let never = row(w.never);
    assert_eq!(never.subject, InvitationSubject::Employee);
    assert_eq!(never.employee_code.as_deref(), Some("E-001"));
    assert_eq!(never.work_email.as_deref(), Some("never@example.test"));
    assert_eq!(never.org_unit_name_en.as_deref(), Some("Warehouse"));
    assert_eq!(never.work_location_id, Some(w.site));
    assert!(never.invite.is_none() && !never.linked && !never.has_personal_email);

    let waiting = row(w.waiting).invite.as_ref().unwrap();
    assert_eq!(waiting.id, w.invite_ids["waiting"]);
    assert_eq!(waiting.kind, InvitationKind::Member);
    assert_eq!(waiting.standing, InvitationStanding::Pending);

    // A cancelled invitation reads as never invited, and still shows what happened.
    let cancelled = row(w.cancelled);
    assert_eq!(cancelled.state, InvitationState::NeverInvited);
    assert_eq!(
        cancelled.invite.as_ref().unwrap().standing,
        InvitationStanding::Revoked
    );

    assert!(row(w.linked).linked);
    assert!(!row(w.accepted).linked);

    // Of the personal e-mail only that one is on file.
    let personal = row(w.no_work_email);
    assert!(personal.has_personal_email && personal.work_email.is_none());
    let text = serde_json::to_string(&everybody).unwrap();
    assert!(!text.contains("\"personal_email\""));
    assert!(!text.contains("new-hire@example.test") && !text.contains("stranger@example.test"));

    let draft = row(w.draft_waiting);
    assert_eq!(draft.subject, InvitationSubject::Draft);
    assert_eq!(draft.employee_code.as_deref(), Some("D-002"));
    assert_eq!(draft.name_en.as_deref(), Some("New Hire"));
    assert_eq!(draft.org_unit_id, Some(w.warehouse));
    assert_eq!(draft.invite.as_ref().unwrap().kind, InvitationKind::Prehire);
    assert!(draft.work_email.is_none() && !draft.linked);
    assert!(row(w.draft_new).invite.is_none());
}

#[tokio::test]
async fn org_unit_and_work_location_narrow_the_list_and_its_counters() {
    let w = World::new().await;
    let warehouse = InvitationFilter {
        org_unit_id: Some(w.warehouse),
        ..InvitationFilter::default()
    };
    assert_eq!(
        ids(&w.all(w.hr, &warehouse, 50).await),
        [w.draft_waiting, w.never, w.waiting, w.cancelled]
    );
    let counts = w.counts(w.hr, &warehouse).await;
    assert_eq!(
        (
            counts.never_invited,
            counts.waiting,
            counts.accepted,
            counts.expired
        ),
        (2, 2, 0, 0)
    );
    // The units below count too; a draft without a unit is in none.
    let company = InvitationFilter {
        org_unit_id: Some(w.company),
        ..InvitationFilter::default()
    };
    let rows = w.all(w.hr, &company, 50).await;
    assert_eq!(rows.len(), 6);
    assert!(!ids(&rows).contains(&w.draft_new));

    // A draft has no work location.
    let site = InvitationFilter {
        work_location_id: Some(w.site),
        ..InvitationFilter::default()
    };
    assert_eq!(ids(&w.all(w.hr, &site, 50).await), [w.never]);
    let counts = w.counts(w.hr, &site).await;
    assert_eq!(
        (
            counts.never_invited,
            counts.waiting,
            counts.accepted,
            counts.expired
        ),
        (1, 0, 0, 0)
    );
    let nowhere = InvitationFilter {
        org_unit_id: Some(Uuid::now_v7()),
        ..InvitationFilter::default()
    };
    assert!(w.all(w.hr, &nowhere, 50).await.is_empty());
}

#[tokio::test]
async fn a_reader_of_one_unit_sees_counts_and_acts_on_his_people_only() {
    let w = World::new().await;
    let reader = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_officer", DataScope::OrgUnit(w.warehouse))],
    )
    .await;
    // No draft: entering employees for the whole company is not his.
    assert_eq!(
        ids(&w.all(reader, &InvitationFilter::default(), 50).await),
        [w.never, w.waiting, w.cancelled]
    );
    let request = PageRequest::new(None, None).unwrap();
    assert!(
        w.page(reader, &InvitationFilter::default(), &request)
            .await
            .limited
    );
    let counts = w.counts(reader, &InvitationFilter::default()).await;
    assert!(counts.limited);
    assert_eq!(
        (
            counts.never_invited,
            counts.waiting,
            counts.accepted,
            counts.expired
        ),
        (2, 1, 0, 0)
    );
    for state in STATES {
        let rows = w.all(reader, &of_state(state), 1).await;
        assert_eq!(i64::try_from(rows.len()).unwrap(), count_of(&counts, state));
    }
    // An employee of another unit and a draft answer exactly like an id that does not exist.
    let asked = [w.waiting, w.expired, w.draft_waiting, Uuid::now_v7()];
    let targets = w
        .targets(reader, InvitationAction::Resend, &asked)
        .await
        .unwrap();
    assert_eq!(
        targets[0].step,
        Ok(InvitationStep::ResendMember {
            invite_id: w.invite_ids["waiting"]
        })
    );
    for target in &targets[1..] {
        assert_eq!(target.step, Err(skip::NOT_FOUND));
    }

    // Without the read right: nothing at all.
    let nobody = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Employee,
    )
    .await;
    let error = w
        .targets(nobody, InvitationAction::Send, &[w.never])
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
}

#[tokio::test]
async fn another_company_finds_nothing_of_this_one() {
    let w = World::new().await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    assert!(
        w.all(stranger, &of_state(InvitationState::Waiting), 50)
            .await
            .is_empty()
    );
    assert!(
        w.all(stranger, &InvitationFilter::default(), 50)
            .await
            .is_empty()
    );
    assert_eq!(
        w.counts(stranger, &InvitationFilter::default()).await,
        InvitationCounts::default()
    );
    let asked = [w.never, w.waiting, w.draft_waiting];
    for action in [
        InvitationAction::Send,
        InvitationAction::Resend,
        InvitationAction::Cancel,
    ] {
        let targets = w.targets(stranger, action, &asked).await.unwrap();
        assert_eq!(targets.len(), 3);
        assert!(
            targets
                .iter()
                .all(|target| target.step == Err(skip::NOT_FOUND))
        );
    }
}

#[tokio::test]
async fn every_bulk_action_names_what_it_does_and_what_it_skips() {
    let w = World::new().await;
    let unknown = Uuid::now_v7();
    let asked = [
        w.never,
        w.waiting,
        w.expired,
        w.linked,
        w.accepted,
        w.no_work_email,
        w.inactive,
        w.cancelled,
        w.draft_new,
        w.draft_waiting,
        unknown,
        // A repeated id counts once.
        w.never,
    ];
    let steps = |targets: Vec<InvitationTarget>| -> Vec<Result<InvitationStep, &'static str>> {
        assert_eq!(
            targets.iter().map(|target| target.id).collect::<Vec<_>>(),
            asked[..11]
        );
        targets.into_iter().map(|target| target.step).collect()
    };
    let invite = |email: &str| {
        Ok(InvitationStep::InviteMember {
            email: Pii::new(email.to_owned()),
        })
    };

    let send = steps(
        w.targets(w.hr, InvitationAction::Send, &asked)
            .await
            .unwrap(),
    );
    assert_eq!(
        send,
        [
            invite("never@example.test"),
            Err(skip::ALREADY_WAITING),
            invite("expired@example.test"),
            Err(skip::ALREADY_ACCEPTED),
            Err(skip::ALREADY_ACCEPTED),
            Err(skip::NO_WORK_EMAIL),
            Err(skip::NOT_FOUND),
            invite("cancelled@example.test"),
            Err(skip::PREHIRE_FROM_DRAFT),
            Err(skip::PREHIRE_FROM_DRAFT),
            Err(skip::NOT_FOUND),
        ]
    );

    let resend = steps(
        w.targets(w.hr, InvitationAction::Resend, &asked)
            .await
            .unwrap(),
    );
    assert_eq!(
        resend,
        [
            Err(skip::NOT_INVITED),
            Ok(InvitationStep::ResendMember {
                invite_id: w.invite_ids["waiting"]
            }),
            Ok(InvitationStep::ResendMember {
                invite_id: w.invite_ids["expired"]
            }),
            Err(skip::ALREADY_ACCEPTED),
            Err(skip::ALREADY_ACCEPTED),
            Err(skip::NOT_INVITED),
            Err(skip::NOT_FOUND),
            Err(skip::NOT_INVITED),
            Err(skip::NOT_INVITED),
            Ok(InvitationStep::ResendPrehire {
                draft_id: w.draft_waiting
            }),
            Err(skip::NOT_FOUND),
        ]
    );

    let cancel = steps(
        w.targets(w.hr, InvitationAction::Cancel, &asked)
            .await
            .unwrap(),
    );
    assert_eq!(
        cancel,
        [
            Err(skip::NOT_INVITED),
            Ok(InvitationStep::RevokeMember {
                invite_id: w.invite_ids["waiting"]
            }),
            Ok(InvitationStep::RevokeMember {
                invite_id: w.invite_ids["expired"]
            }),
            Err(skip::ALREADY_ACCEPTED),
            Err(skip::ALREADY_ACCEPTED),
            Err(skip::NOT_INVITED),
            Err(skip::NOT_FOUND),
            Err(skip::NOT_INVITED),
            Err(skip::NOT_INVITED),
            Ok(InvitationStep::CancelPrehire {
                draft_id: w.draft_waiting
            }),
            Err(skip::NOT_FOUND),
        ]
    );

    for ids in [Vec::new(), (0..101).map(|_| Uuid::now_v7()).collect()] {
        let error = w
            .targets(w.hr, InvitationAction::Resend, &ids)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(error.details[0].field, "ids");
        assert_eq!(error.details[0].code, "COUNT_OUT_OF_RANGE");
    }
}

#[tokio::test]
async fn a_cursor_of_another_list_is_refused() {
    let w = World::new().await;
    let caller = Caller {
        principal: w.hr,
        access: &ACCESS,
    };
    let ctx = Ctx {
        database: w.db.app_user(),
        keyring: Some(&w.keyring),
        caller: &caller,
    };
    for cursor in ["zz", "7e44_00000000000000000000000000000000"] {
        let request = PageRequest::new(None, Some(cursor.to_owned())).unwrap();
        let (mut tx, reader) = invitations::open(&ctx).await.unwrap();
        let error = invitations::list(
            &mut tx,
            &ctx,
            &reader,
            &w.facts,
            &InvitationFilter::default(),
            &request,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed, "{cursor}");
        assert_eq!(error.details[0].field, "cursor");
    }
}
