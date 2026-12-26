//! Layer 4 `settingshub` (card T-0146, UX spec 08): one place for every company setting.
//!
//! - [`hub`] — the section cards the caller may open (§2.1), with their status: keys changed from
//!   the default, the latest change (who and when), and for list sections the item count.
//! - [`setup`] — the company setup checklist (§3), computed from data, never ticked by hand (D4).
//! - [`settings`] — the company settings the caller may read, with the changer's name.
//!
//! Rules (orch, T-0146): the hub never grants anything — every module is called with the caller's
//! own permissions; a section the caller may not read is not listed and not counted anywhere (D1);
//! a step whose section he may not read is left out of the checklist.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use access::{Caller, Permission};
use attendance::Attendance;
use db::Database;
use kernel::{AppError, Clock, ErrorCode, PageRequest, Timestamp};
use leave::Leave;
use payroll::Payroll;
use serde::Serialize;
use tenancy::settings::{SettingChanger, SettingGroup, SettingRights, SettingView, holds};
use uuid::Uuid;

/// A card of the settings hub (spec 08 §2.1), in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettingsSection {
    Company,
    Org,
    Positions,
    General,
    Calendar,
    Patterns,
    Attendance,
    Leave,
    Payroll,
    PayComponents,
    Eos,
    /// The loan policy (card T-0154, spec 13 §9).
    Loans,
    RequestTypes,
    Discipline,
    Letters,
    Custody,
    Users,
    Roles,
    Security,
    Alerts,
    Audit,
}

/// One section card the caller may open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HubSection {
    pub section: SettingsSection,
    /// True when the caller holds the section's change permission.
    pub can_change: bool,
    /// Keys of this section that differ from the default; null for a list section or when the
    /// caller may not read its keys.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub changed_count: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub last_changed_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub last_changed_by: Option<SettingChanger>,
    /// Number of items of a list section (ORG = org units, POSITIONS = positions); null otherwise.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub list_count: Option<i32>,
}

/// The hub: only the sections the caller may read, in display order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettingsHub {
    pub sections: Vec<HubSection>,
}

/// A step of the company setup checklist (spec 08 §3), in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SetupStep {
    CompanyProfile,
    WorkWeek,
    Holidays,
    OrgStructure,
    DefaultPattern,
    LeaveTypes,
    PayComponents,
    UsersAndRoles,
    AdminMfa,
}

/// One checklist step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SetupStepStatus {
    pub step: SetupStep,
    /// The section the step's [فتح] link opens.
    pub section: SettingsSection,
    /// Computed from the company's data, never ticked by hand.
    pub done: bool,
}

/// The checklist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettingsSetup {
    /// The setting `setup.checklist_hidden`.
    pub hidden: bool,
    /// Only the steps whose section the caller may read, in order.
    pub steps: Vec<SetupStepStatus>,
}

/// Read and change permission of a section, and the setting groups it shows (spec 08 §2.1).
#[derive(Debug, Clone, Copy)]
pub struct SectionDef {
    pub section: SettingsSection,
    pub read: Permission,
    pub change: Option<Permission>,
    pub groups: &'static [SettingGroup],
}

const fn p(code: &'static str) -> Permission {
    Permission::new(code)
}

const fn def(
    section: SettingsSection,
    read: &'static str,
    change: Option<&'static str>,
    groups: &'static [SettingGroup],
) -> SectionDef {
    SectionDef {
        section,
        read: p(read),
        change: match change {
            Some(code) => Some(p(code)),
            None => None,
        },
        groups,
    }
}

/// The section map of spec 08 §2.1. Codes are the modules' own (the api test checks every one is
/// in the permission registry); the hub only looks them up.
pub const SECTIONS: [SectionDef; 21] = {
    use SettingGroup as G;
    use SettingsSection as S;
    const SETTINGS_READ: &str = "platform.settings.read";
    const SETTINGS_UPDATE: &str = "platform.settings.update";
    [
        def(
            S::Company,
            "platform.company.read",
            Some("platform.company.update"),
            &[],
        ),
        def(
            S::Org,
            "people.employee.read",
            Some("people.employee.write"),
            &[],
        ),
        def(
            S::Positions,
            "people.employee.read",
            Some("people.employee.write"),
            &[],
        ),
        def(
            S::General,
            SETTINGS_READ,
            Some(SETTINGS_UPDATE),
            &[G::General, G::Dates],
        ),
        def(
            S::Calendar,
            SETTINGS_READ,
            Some(SETTINGS_UPDATE),
            &[G::WorkDays],
        ),
        def(
            S::Patterns,
            "time.attendance.read",
            Some("time.shift.manage"),
            &[],
        ),
        def(
            S::Attendance,
            SETTINGS_READ,
            Some("time.shift.manage"),
            &[G::Attendance],
        ),
        def(
            S::Leave,
            "leave.request.read",
            Some("leave.type.manage"),
            &[G::Leave],
        ),
        def(
            S::Payroll,
            "payroll.run.read",
            Some("payroll.component.manage"),
            &[G::Payroll],
        ),
        def(
            S::PayComponents,
            "payroll.run.read",
            Some("payroll.component.manage"),
            &[],
        ),
        def(S::Eos, "eos.settlement.read", Some("eos.rule.manage"), &[]),
        // T-0154: the loan policy keys (`loans.loan.read` is everyone's, so the manager code reads).
        def(
            S::Loans,
            "loans.loan.manage",
            Some("loans.loan.manage"),
            &[G::Loans],
        ),
        def(
            S::RequestTypes,
            "approvals.type.read",
            Some("approvals.type.manage"),
            &[],
        ),
        def(
            S::Discipline,
            "discipline.violation.read",
            Some("discipline.rule.manage"),
            &[G::Discipline],
        ),
        def(
            S::Letters,
            "letters.template.read",
            Some("letters.template.manage"),
            &[],
        ),
        def(
            S::Custody,
            "custody.asset.read",
            Some("custody.asset.manage"),
            &[],
        ),
        def(
            S::Users,
            "platform.user.read",
            Some("platform.role.assign"),
            &[],
        ),
        def(
            S::Roles,
            "platform.role.read",
            Some("platform.role.manage"),
            &[],
        ),
        def(
            S::Security,
            SETTINGS_READ,
            Some(SETTINGS_UPDATE),
            &[G::Security],
        ),
        def(
            S::Alerts,
            SETTINGS_READ,
            Some(SETTINGS_UPDATE),
            &[G::Alerts, G::Today],
        ),
        def(S::Audit, "platform.audit.read", None, &[]),
    ]
};

/// The modules the hub reads through.
#[derive(Clone)]
pub struct SettingsHubModule {
    pub database: Database,
    pub clock: Arc<dyn Clock>,
}

impl SettingsHubModule {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        SettingsHubModule { database, clock }
    }

    fn leave(&self) -> Leave {
        Leave::new(self.database.clone(), self.clock.clone())
    }

    fn attendance(&self) -> Attendance {
        Attendance::new(
            self.database.clone(),
            self.clock.clone(),
            Arc::new(leave::calendar::LeaveCalendar),
        )
    }

    fn payroll(&self) -> Payroll {
        Payroll::new(
            self.database.clone(),
            self.clock.clone(),
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        )
    }

    fn people<'a>(&'a self, caller: &'a Caller<'a>) -> people::Ctx<'a> {
        people::Ctx {
            database: &self.database,
            keyring: None,
            caller,
        }
    }
}

/// What the caller may do with one section.
#[derive(Debug, Clone, Copy)]
struct Access {
    def: SectionDef,
    visible: bool,
    can_change: bool,
    keys_readable: bool,
}

/// A section is visible with its read or change permission at scope ALL, or when the caller may
/// read one of its setting groups (spec 08 §5.2: a payroll officer opens his own section).
fn decide(def: SectionDef, read: bool, change: bool, rights: &SettingRights) -> Access {
    let keys_readable = def.groups.iter().any(|g| rights.can_read(*g));
    let keys_changeable = def.groups.iter().any(|g| rights.can_change(*g));
    Access {
        def,
        visible: read || change || keys_readable,
        can_change: change || keys_changeable,
        keys_readable,
    }
}

async fn section_access(
    database: &Database,
    caller: &Caller<'_>,
) -> Result<(Vec<Access>, SettingRights), AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    let rights = SettingRights::of(&mut tx, caller).await?;
    let mut held: HashMap<Permission, bool> = HashMap::new();
    let mut access = Vec::with_capacity(SECTIONS.len());
    for def in SECTIONS {
        let mut wanted = vec![def.read];
        wanted.extend(def.change);
        for permission in wanted {
            if let std::collections::hash_map::Entry::Vacant(slot) = held.entry(permission) {
                slot.insert(holds(&mut tx, caller, permission).await?);
            }
        }
        let read = held.get(&def.read).copied().unwrap_or(false);
        let change = def
            .change
            .is_some_and(|c| held.get(&c).copied().unwrap_or(false));
        access.push(decide(def, read, change, &rights));
    }
    tx.commit().await?;
    Ok((access, rights))
}

/// A module call the caller may not make (403) or that finds nothing for him (404) is `None`.
fn optional<T>(result: Result<T, AppError>) -> Result<Option<T>, AppError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if matches!(error.code, ErrorCode::Forbidden | ErrorCode::NotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

fn count(len: usize) -> i32 {
    i32::try_from(len).unwrap_or(i32::MAX)
}

/// The settings hub of the caller. 403 when he may open no section at all (spec 08 §1 Denied).
pub async fn hub(module: &SettingsHubModule, caller: &Caller<'_>) -> Result<SettingsHub, AppError> {
    let (access, rights) = section_access(&module.database, caller).await?;
    if !access.iter().any(|a| a.visible) {
        tracing::info!("access denied: no settings section readable");
        return Err(access::AccessDenied.into());
    }
    let views = if rights.reads_any() {
        settings(module, caller).await?
    } else {
        Vec::new()
    };
    let mut sections = Vec::new();
    for a in access.iter().filter(|a| a.visible) {
        let mut card = HubSection {
            section: a.def.section,
            can_change: a.can_change,
            changed_count: None,
            last_changed_at: None,
            last_changed_by: None,
            list_count: None,
        };
        if a.keys_readable {
            let mine: Vec<&SettingView> = views
                .iter()
                .filter(|v| a.def.groups.contains(&v.group))
                .collect();
            card.changed_count = Some(count(mine.iter().filter(|v| !v.is_default).count()));
            if let Some(latest) = mine
                .iter()
                .filter(|v| v.changed_at.is_some())
                .max_by_key(|v| v.changed_at)
            {
                card.last_changed_at = latest.changed_at;
                card.last_changed_by.clone_from(&latest.changed_by);
            }
        }
        card.list_count = match a.def.section {
            SettingsSection::Org => {
                optional(people::org_units::list(&module.people(caller)).await)?
                    .map(|list| count(list.items.len()))
            }
            SettingsSection::Positions => {
                optional(people::positions::list(&module.people(caller)).await)?
                    .map(|list| count(list.items.len()))
            }
            _ => None,
        };
        sections.push(card);
    }
    Ok(SettingsHub { sections })
}

/// Needs `platform.company.update` (company setup; by default the owner and the HR admin, as spec 08
/// §1 asks — `platform.settings.update` is the owner's alone). Each step is
/// computed through its module with the caller's permissions; a step whose section the caller may
/// not read, or whose module refuses him, is left out.
pub async fn setup(
    module: &SettingsHubModule,
    caller: &Caller<'_>,
) -> Result<SettingsSetup, AppError> {
    let (settings_now, leave_types_reviewed) = {
        let mut tx = module
            .database
            .begin_tenant(&caller.principal.tenant)
            .await?;
        caller.require(&mut tx, tenancy::COMPANY_UPDATE).await?;
        let settings_now = tenancy::current_settings(&mut tx).await?;
        // "Reviewed" = a user (not the system seed) changed a leave type at least once.
        let reviewed = audit::latest::latest_per_field(
            &mut tx,
            "leave_type",
            &[leave::types::TYPE_VERSION_CREATE],
        )
        .await?
        .values()
        .any(|change| change.membership_id.is_some());
        tx.commit().await?;
        (settings_now, reviewed)
    };
    let (access, _) = section_access(&module.database, caller).await?;
    let visible: BTreeSet<SettingsSection> = access
        .iter()
        .filter(|a| a.visible)
        .map(|a| a.def.section)
        .collect();

    let mut steps = Vec::new();
    let mut push = |step: SetupStep, section: SettingsSection, done: Option<bool>| {
        if let Some(done) = done.filter(|_| visible.contains(&section)) {
            steps.push(SetupStepStatus {
                step,
                section,
                done,
            });
        }
    };
    let first_page = PageRequest::new(Some(3), None)?;

    let entities = if visible.contains(&SettingsSection::Company) {
        optional(tenancy::legal_entities::list(&module.database, caller, &first_page).await)?
    } else {
        None
    };
    push(
        SetupStep::CompanyProfile,
        SettingsSection::Company,
        entities.map(|page| !page.items.is_empty()),
    );
    push(
        SetupStep::WorkWeek,
        SettingsSection::Calendar,
        Some(!settings_now.weekend_days.is_empty()),
    );
    let holidays = if visible.contains(&SettingsSection::Calendar) {
        let leave = module.leave();
        let year = chrono::Datelike::year(&leave.today());
        optional(leave::holidays::list(&leave, caller, year).await)?
    } else {
        None
    };
    push(
        SetupStep::Holidays,
        SettingsSection::Calendar,
        // T-0254 S4: the seeded holidays are only proposed until HR confirms one.
        holidays.map(|list| {
            list.items
                .iter()
                .any(|holiday| holiday.status == leave::holidays::HolidayStatus::Confirmed)
        }),
    );
    let units = if visible.contains(&SettingsSection::Org) {
        optional(people::org_units::list(&module.people(caller)).await)?
    } else {
        None
    };
    push(
        SetupStep::OrgStructure,
        SettingsSection::Org,
        units.map(|list| !list.items.is_empty()),
    );
    // The T-0144 work patterns (T-0158, q377-11 / b146-3): done when an active pattern is the
    // company default.
    let patterns = if visible.contains(&SettingsSection::Patterns) {
        optional(attendance::patterns::list(&module.attendance(), caller, false).await)?
    } else {
        None
    };
    push(
        SetupStep::DefaultPattern,
        SettingsSection::Patterns,
        patterns.map(|list| list.items.iter().any(|p| p.is_default && p.active)),
    );
    push(
        SetupStep::LeaveTypes,
        SettingsSection::Leave,
        Some(leave_types_reviewed),
    );
    let rates = if visible.contains(&SettingsSection::PayComponents) {
        optional(payroll::gosi::list(&module.payroll(), caller).await)?
    } else {
        None
    };
    push(
        SetupStep::PayComponents,
        SettingsSection::PayComponents,
        rates.map(|list| !list.items.is_empty()),
    );
    let members = if visible.contains(&SettingsSection::Users) {
        optional(access::users::list_members(&module.database, caller, &first_page).await)?
    } else {
        None
    };
    push(
        SetupStep::UsersAndRoles,
        SettingsSection::Users,
        members.map(|page| {
            page.items
                .iter()
                .filter(|m| m.status == access::users::MembershipStatus::Active)
                .count()
                >= 2
        }),
    );
    // OWNER and HR_ADMIN must use two-step verification under both MFA policies (sign-in refuses
    // them without it, spec platform-core §5), so every admin is enrolled whenever he can act.
    push(SetupStep::AdminMfa, SettingsSection::Security, Some(true));

    Ok(SettingsSetup {
        hidden: settings_now.setup_checklist_hidden,
        steps,
    })
}

/// The company settings the caller may read (tenancy rules), with the changer's employee name.
pub async fn settings(
    module: &SettingsHubModule,
    caller: &Caller<'_>,
) -> Result<Vec<SettingView>, AppError> {
    let mut views = tenancy::settings::list_visible_settings(&module.database, caller).await?;
    let names = changer_names(
        &module.database,
        caller,
        views
            .iter()
            .filter_map(|v| v.changed_by.as_ref().map(|by| by.membership_id)),
    )
    .await?;
    apply_names(&mut views, &names);
    Ok(views)
}

/// Fills the changer's names from `names`; a membership missing there keeps null names.
fn apply_names(views: &mut [SettingView], names: &BTreeMap<Uuid, (String, String)>) {
    for by in views.iter_mut().filter_map(|v| v.changed_by.as_mut()) {
        if let Some((ar, en)) = names.get(&by.membership_id) {
            by.display_name_ar = Some(ar.clone());
            by.display_name_en = Some(en.clone());
        }
    }
}

/// membership → (Arabic, English) full name of its employee. Users without an employee are missing.
/// Names are an employee read: without `people.employee.read` for the whole company nothing is
/// returned and every name stays null (card T-0158, s379-2).
async fn changer_names(
    database: &Database,
    caller: &Caller<'_>,
    memberships: impl Iterator<Item = Uuid>,
) -> Result<BTreeMap<Uuid, (String, String)>, AppError> {
    let memberships: BTreeSet<Uuid> = memberships.collect();
    let mut names = BTreeMap::new();
    if memberships.is_empty() {
        return Ok(names);
    }
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    if !holds(&mut tx, caller, people::EMPLOYEE_READ).await? {
        tx.commit().await?;
        return Ok(names);
    }
    let mut employee_of = HashMap::new();
    for membership in memberships {
        if let Some(employee) =
            people::directory::employee_of_membership(&mut tx, membership).await?
        {
            employee_of.insert(employee, membership);
        }
    }
    let ids: Vec<Uuid> = employee_of.keys().copied().collect();
    for employee in people::insights::employee_refs(&mut tx, &ids).await? {
        if let Some(membership) = employee_of.get(&employee.id) {
            names.insert(*membership, (employee.full_name_ar, employee.full_name_en));
        }
    }
    tx.commit().await?;
    Ok(names)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn access_of(
        section: SettingsSection,
        read: bool,
        change: bool,
        rights: SettingRights,
    ) -> Access {
        let def = SECTIONS
            .iter()
            .copied()
            .find(|d| d.section == section)
            .unwrap();
        decide(def, read, change, &rights)
    }

    #[test]
    fn changer_names_stay_null_when_not_given() {
        let membership = Uuid::from_u128(7);
        let def = tenancy::settings::SETTINGS[0];
        let view = || SettingView {
            key: def.key.to_owned(),
            group: def.group,
            value_type: def.value_type,
            value: def.default_value(),
            default_value: def.default_value(),
            is_default: true,
            can_change: false,
            changed_at: None,
            changed_by: Some(SettingChanger {
                membership_id: membership,
                display_name_ar: None,
                display_name_en: None,
            }),
        };
        // No names (the caller lacks people.employee.read): null, not the name.
        let mut views = vec![view()];
        apply_names(&mut views, &BTreeMap::new());
        let by = views[0].changed_by.as_ref().unwrap();
        assert!(by.display_name_ar.is_none() && by.display_name_en.is_none());
        let names = BTreeMap::from([(membership, ("أ".to_owned(), "A".to_owned()))]);
        apply_names(&mut views, &names);
        let by = views[0].changed_by.as_ref().unwrap();
        assert_eq!(by.display_name_en.as_deref(), Some("A"));
    }

    #[test]
    fn sections_follow_spec_08_order_and_are_unique() {
        let order: Vec<SettingsSection> = SECTIONS.iter().map(|d| d.section).collect();
        let mut sorted = order.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(order, sorted, "display order = enum order, no duplicates");
        // Every setting group shown in the hub belongs to exactly one section.
        let mut groups: Vec<SettingGroup> = SECTIONS
            .iter()
            .flat_map(|d| d.groups.iter().copied())
            .collect();
        let total = groups.len();
        groups.dedup();
        assert_eq!(groups.len(), total);
        for def in tenancy::settings::SETTINGS {
            let shown = SECTIONS.iter().any(|d| d.groups.contains(&def.group));
            let hidden = matches!(def.group, SettingGroup::Company | SettingGroup::Setup);
            assert!(shown != hidden, "{}", def.key);
        }
    }

    #[test]
    fn a_payroll_officer_sees_only_his_pay_cards() {
        let rights = SettingRights {
            payroll: true,
            ..SettingRights::default()
        };
        // Only payroll.component.manage held: read permissions of other sections are not.
        let visible: Vec<SettingsSection> = SECTIONS
            .iter()
            .map(|d| {
                let change = d
                    .change
                    .is_some_and(|c| c.to_string() == "payroll.component.manage");
                decide(*d, false, change, &rights)
            })
            .filter(|a| a.visible)
            .map(|a| a.def.section)
            .collect();
        assert_eq!(
            visible,
            [SettingsSection::Payroll, SettingsSection::PayComponents]
        );
        let payroll = access_of(SettingsSection::Payroll, false, true, rights);
        assert!(payroll.can_change && payroll.keys_readable);
        let calendar = access_of(SettingsSection::Calendar, false, false, rights);
        assert!(!calendar.visible && !calendar.can_change);
    }

    #[test]
    fn the_settings_admin_changes_attendance_keys_without_the_shift_permission() {
        let admin = SettingRights {
            settings_read: true,
            settings_update: true,
            ..SettingRights::default()
        };
        let attendance = access_of(SettingsSection::Attendance, true, false, admin);
        assert!(attendance.visible && attendance.can_change && attendance.keys_readable);
        // A list section never shows key counts.
        let org = access_of(SettingsSection::Org, true, false, admin);
        assert!(org.visible && !org.can_change && !org.keys_readable);
        // Nothing held: nothing visible.
        let none = access_of(
            SettingsSection::Audit,
            false,
            false,
            SettingRights::default(),
        );
        assert!(!none.visible);
    }
}
