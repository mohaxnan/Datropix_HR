import type { Schemas } from '@datropix/api-client';
import { TIME_PATHS } from '@/modules/time/paths';
import type { SettingGroup } from './settingsModel';

/** A hub card (contract `SettingsSection`, spec 08 §2.1). */
export type SettingsSection = Schemas['SettingsSection'];
/** A card of the hub: a server section, or one the server's list does not know yet (`needs`). */
export type HubCard = SettingsSection | 'TASK_RULES' | 'PAY_GROUPS';
export type HubSection = Schemas['HubSection'];
export type SetupStepStatus = Schemas['SetupStepStatus'];

export type Cluster = 'company' | 'time' | 'pay' | 'processes' | 'security';
export const CLUSTER_ORDER: readonly Cluster[] = ['company', 'time', 'pay', 'processes', 'security'];

/** A managed list or editor that lives inside a section ("أنواع الإجازات ›"). Searchable on its own. */
export interface SectionLink {
  /** i18n id under `hub.link.*` (label) and `hub.syn.*` (search words). */
  readonly id: string;
  readonly href: string;
  /** Offered only to the holder of this permission: without it the page answers "no". */
  readonly needs?: string;
}

export interface SectionDef {
  readonly section: HubCard;
  /** URL slug under `/admin/settings/<slug>` (an alias that opens `href`). */
  readonly slug: string;
  readonly cluster: Cluster;
  /** Where the card opens. Key sections open their own page under `/admin/settings/`. */
  readonly href: string;
  /** Key groups shown on the key page (empty: the card opens a list page elsewhere). */
  readonly groups: readonly SettingGroup[];
  /** The permission that changes this section (shown as "controlled by", spec 08 §2.2). */
  readonly changeCode: string | null;
  /** The permissions that open it (menu entry of the hub, routePermissions). */
  readonly readCodes: readonly string[];
  readonly links: readonly SectionLink[];
  /** Not in `GET /v1/settings/hub` (T-0148 W2): shown to the holder of this permission. */
  readonly needs?: string;
}

const S = '/admin/settings';

/**
 * Every section the hub can show, in display order (spec 08 §2.1). The server says WHICH of them the
 * caller may open (`GET /v1/settings/hub`); a section whose page is not built is left out here (D1).
 * `USERS` opens the users list (`/admin/users`, T-0093 part 3: invitations, deactivate / reactivate).
 */
export const SECTIONS: readonly SectionDef[] = [
  {
    section: 'COMPANY',
    slug: 'company',
    cluster: 'company',
    href: '/admin/company',
    groups: [],
    changeCode: 'platform.company.update',
    readCodes: ['platform.company.read'],
    links: [{ id: 'legal_entities', href: '/admin/company' }],
  },
  {
    section: 'ORG',
    slug: 'org',
    cluster: 'company',
    href: '/people/org',
    groups: [],
    changeCode: 'people.employee.write',
    readCodes: ['people.employee.read'],
    links: [
      { id: 'work_locations', href: '/people/work-locations' },
      // The company's own catalogues (T-0249 S1): changed only by a company-wide writer, so offered to writers.
      { id: 'business_units', href: '/people/business-units', needs: 'people.employee.write' },
      { id: 'grades', href: '/people/grades', needs: 'people.employee.write' },
      // T-0249 S2: areas above the work locations, same rule.
      { id: 'areas', href: '/people/areas', needs: 'people.employee.write' },
      // The company's own employee fields (T-0238): defined with the file's write right.
      { id: 'employee_fields', href: '/people/fields' },
      // What a new hire fills himself before day one (T-0264 S1): a company-wide writer's form.
      { id: 'prehire_form', href: '/people/prehire-form', needs: 'people.employee.write' },
      // Employee groups (T-0172): who a setting applies to, defined once.
      { id: 'employee_groups', href: '/people/groups' },
    ],
  },
  {
    section: 'POSITIONS',
    slug: 'positions',
    cluster: 'company',
    href: '/people/positions',
    groups: [],
    changeCode: 'people.employee.write',
    readCodes: ['people.employee.read'],
    links: [],
  },
  {
    section: 'GENERAL',
    slug: 'general',
    cluster: 'time',
    href: `${S}/general`,
    groups: ['GENERAL', 'DATES'],
    changeCode: 'platform.settings.update',
    readCodes: ['platform.settings.read', 'platform.settings.update'],
    links: [],
  },
  {
    section: 'CALENDAR',
    slug: 'calendar',
    cluster: 'time',
    href: `${S}/calendar`,
    groups: ['WORK_DAYS'],
    changeCode: 'platform.settings.update',
    readCodes: ['platform.settings.read', 'platform.settings.update'],
    links: [{ id: 'holidays', href: '/admin/leave?tab=holidays' }],
  },
  {
    section: 'PATTERNS',
    slug: 'patterns',
    cluster: 'time',
    href: '/admin/time',
    groups: [],
    changeCode: 'time.shift.manage',
    readCodes: ['time.attendance.read', 'time.shift.manage'],
    links: [{ id: 'shift_assignments', href: '/admin/time' }],
  },
  {
    section: 'ATTENDANCE',
    slug: 'attendance',
    cluster: 'time',
    href: `${S}/attendance`,
    groups: ['ATTENDANCE'],
    changeCode: 'time.shift.manage',
    readCodes: ['platform.settings.read', 'time.shift.manage'],
    // Special cases (punch exempt, Ramadan reduced hours) live with the attendance rules (spec 08 §2.3).
    links: [
      // Overtime, excuse and punch-correction policies (T-0237): read with a company-wide attendance read.
      { id: 'time_policies', href: TIME_PATHS.policies, needs: 'time.attendance.read' },
      // Punch places (T-0242 W1): fences, location policies and groups for self check-in / check-out.
      { id: 'punch_places', href: TIME_PATHS.punchPlaces(), needs: 'time.attendance.read' },
      { id: 'special_cases', href: TIME_PATHS.specialCases },
      { id: 'shifts', href: '/admin/time' },
    ],
  },
  {
    section: 'LEAVE',
    slug: 'leave',
    cluster: 'time',
    href: `${S}/leave`,
    groups: ['LEAVE'],
    changeCode: 'leave.type.manage',
    readCodes: ['platform.settings.read', 'leave.type.manage', 'leave.request.read'],
    links: [
      { id: 'leave_types', href: '/admin/leave' },
      // Annual entitlements per company and per employee (T-0252 S1).
      { id: 'leave_entitlements', href: '/admin/leave?tab=entitlements' },
      { id: 'holidays', href: '/admin/leave?tab=holidays' },
    ],
  },
  {
    // Several pay schedules in one legal entity (T-0250 S1).
    section: 'PAY_GROUPS',
    slug: 'pay-groups',
    cluster: 'pay',
    href: '/payroll/pay-groups',
    groups: [],
    changeCode: null,
    readCodes: ['payroll.run.read'],
    links: [],
    needs: 'payroll.run.read',
  },
  {
    section: 'PAY_COMPONENTS',
    slug: 'pay-components',
    cluster: 'pay',
    href: `${S}/pay-components`,
    groups: [],
    changeCode: 'payroll.component.manage',
    readCodes: ['payroll.run.read', 'payroll.component.manage'],
    links: [{ id: 'gosi_rates', href: `${S}/social-insurance` }],
  },
  {
    // The company's rules for loans (T-0154), in the loans tab of the pay components (T-0280 S2).
    section: 'LOANS',
    slug: 'loan-policy',
    cluster: 'pay',
    href: `${S}/pay-components?tab=loans`,
    groups: ['LOANS'],
    changeCode: 'loans.loan.manage',
    readCodes: ['platform.settings.read', 'platform.settings.update', 'loans.loan.manage'],
    links: [],
  },
  {
    section: 'EOS',
    slug: 'eos',
    cluster: 'pay',
    href: `${S}/eos`,
    groups: [],
    changeCode: 'eos.rule.manage',
    readCodes: ['eos.settlement.read', 'eos.rule.manage'],
    links: [{ id: 'eos_rules', href: `${S}/eos` }],
  },
  {
    section: 'PAYROLL',
    slug: 'payroll',
    cluster: 'pay',
    href: `${S}/payroll`,
    groups: ['PAYROLL'],
    changeCode: 'payroll.component.manage',
    readCodes: ['platform.settings.read', 'payroll.component.manage', 'payroll.run.read'],
    links: [
      { id: 'gosi_rates', href: `${S}/social-insurance` },
      { id: 'eos_rules', href: `${S}/eos` },
      { id: 'entry_names', href: '/payroll/names', needs: 'payroll.run.manage' },
      // How the wage of a day and a part month are calculated, per company and per pay group (T-0251 S1).
      { id: 'pay_calculation', href: '/payroll/calculation-settings', needs: 'payroll.run.read' },
    ],
  },
  {
    section: 'REQUEST_TYPES',
    slug: 'request-types',
    cluster: 'processes',
    href: '/admin/request-types',
    groups: [],
    changeCode: 'approvals.type.manage',
    readCodes: ['approvals.type.read', 'approvals.type.manage'],
    links: [{ id: 'approval_chains', href: '/admin/request-types' }],
  },
  {
    section: 'TASK_RULES',
    slug: 'task-rules',
    cluster: 'processes',
    href: '/tasks/rules',
    groups: [],
    changeCode: 'tasks.rule.manage',
    readCodes: ['tasks.rule.manage'],
    // The company's own tasks (T-0209) and the exit plans (T-0258) are kept with the rules (same right).
    links: [
      { id: 'company_tasks', href: '/tasks/company' },
      { id: 'exit_plans', href: '/tasks/exit-plans' },
    ],
    needs: 'tasks.rule.manage',
  },
  {
    section: 'DISCIPLINE',
    slug: 'discipline',
    cluster: 'processes',
    href: `${S}/discipline`,
    groups: ['DISCIPLINE'],
    changeCode: 'discipline.rule.manage',
    readCodes: ['platform.settings.read', 'discipline.rule.manage', 'discipline.violation.read'],
    links: [
      { id: 'violation_types', href: '/discipline/table' },
      { id: 'violation_severities', href: '/discipline/table?view=severities' },
    ],
  },
  {
    section: 'LETTERS',
    slug: 'letters',
    cluster: 'processes',
    href: '/admin/letter-templates',
    groups: [],
    changeCode: 'letters.template.manage',
    readCodes: ['letters.template.read', 'letters.template.manage'],
    links: [],
  },
  {
    section: 'CUSTODY',
    slug: 'custody',
    cluster: 'processes',
    href: '/custody/assets',
    groups: [],
    changeCode: 'custody.asset.manage',
    readCodes: ['custody.asset.read', 'custody.asset.manage'],
    links: [{ id: 'custody_types', href: '/custody/types' }],
  },
  {
    section: 'USERS',
    slug: 'users',
    cluster: 'security',
    href: '/admin/users',
    groups: [],
    changeCode: 'platform.role.assign',
    readCodes: ['platform.user.read', 'platform.role.assign'],
    links: [],
  },
  {
    section: 'ROLES',
    slug: 'roles',
    cluster: 'security',
    href: '/admin/roles',
    groups: [],
    changeCode: 'platform.role.manage',
    readCodes: ['platform.role.read', 'platform.role.manage'],
    links: [
      { id: 'role_lookup', href: '/admin/roles/lookup' },
      { id: 'role_compare', href: '/admin/roles/compare' },
    ],
  },
  {
    section: 'SECURITY',
    slug: 'security',
    cluster: 'security',
    href: `${S}/security`,
    groups: ['SECURITY'],
    changeCode: 'platform.settings.update',
    readCodes: ['platform.settings.read', 'platform.settings.update'],
    links: [],
  },
  {
    section: 'ALERTS',
    slug: 'alerts',
    cluster: 'security',
    href: `${S}/alerts`,
    groups: ['ALERTS', 'TODAY'],
    changeCode: 'platform.settings.update',
    readCodes: ['platform.settings.read', 'platform.settings.update'],
    links: [
      { id: 'alert_schedule', href: '/admin/alerts' },
      // Notices by e-mail (T-0173 S4): the company's own mail server, the kinds, a test mail.
      { id: 'email', href: '/admin/email', needs: 'alerts.email.manage' },
      // The mail log, "send again" and the people who get no e-mail (T-0173 S4 on the S2 log).
      { id: 'email_log', href: '/admin/email/log', needs: 'alerts.email.manage' },
    ],
  },
  {
    section: 'AUDIT',
    slug: 'audit',
    cluster: 'security',
    href: '/admin/audit',
    groups: [],
    changeCode: null,
    readCodes: ['platform.audit.read'],
    links: [],
  },
];

/**
 * The sections people open most (spec 08 §1 "3 popular sections" for a search without result), most
 * popular first. A fixed product choice — there is no usage tracking.
 */
export const POPULAR_SECTIONS: readonly SettingsSection[] = [
  'CALENDAR',
  'ATTENDANCE',
  'LEAVE',
  'PAYROLL',
  'ROLES',
  'SECURITY',
  'GENERAL',
];

/** Up to `count` of the caller's visible sections, popular ones first, then the rest in display order. */
export function popularSections(visible: readonly SectionDef[], count: number): SectionDef[] {
  const rank = (def: SectionDef) => {
    const index = POPULAR_SECTIONS.findIndex((section) => section === def.section);
    return index === -1 ? POPULAR_SECTIONS.length : index;
  };
  return [...visible].sort((a, b) => rank(a) - rank(b)).slice(0, count);
}

const BY_SECTION = new Map<HubCard, SectionDef>(SECTIONS.map((def) => [def.section, def]));
const BY_SLUG = new Map(SECTIONS.map((def) => [def.slug, def]));

export function sectionDef(section: HubCard): SectionDef | undefined {
  return BY_SECTION.get(section);
}

export function sectionBySlug(slug: string): SectionDef | undefined {
  return BY_SLUG.get(slug);
}

/** The section whose key page shows `group` (ATTENDANCE keys live in «قواعد الحضور», spec 08 §2.3). */
export function sectionOfGroup(group: SettingGroup): SectionDef | undefined {
  return SECTIONS.find((def) => def.groups.includes(group));
}

/** The page of one setting: it opens there and gets the focus. */
export function hrefOfKey(def: SectionDef, key: string): string {
  return `${def.href}${def.href.includes('?') ? '&' : '?'}focus=${encodeURIComponent(key)}`;
}

/** True when the card opens a key page of this module (not a list page elsewhere). */
export function isKeySection(def: SectionDef): boolean {
  return def.groups.length > 0;
}

/**
 * The side-nav entry «الإعدادات» is listed for holders of an ADMIN code: a section's change code, or a
 * platform read. Plain module reads (`approvals.type.read`, `leave.request.read`…) are held by managers and
 * employees with a team scope, and the server shows no section for those — they would land on "denied".
 * A deep link still works for anyone; the server decides (`GET /v1/settings/hub`).
 */
export const HUB_MENU_CODES: readonly string[] = [
  ...new Set([
    ...SECTIONS.flatMap((def) => (def.changeCode ? [def.changeCode] : [])),
    ...SECTIONS.flatMap((def) => def.readCodes.filter((code) => code.startsWith('platform.'))),
  ]),
];

/** i18n key part of a permission code (i18next keys cannot contain dots). */
export function permissionKey(code: string): string {
  return code.replaceAll('.', '_');
}

/** Static "affects" map (spec 08 §6.3): setting key → i18n id under `hub.affects.*`. */
export const AFFECTS: Readonly<Record<string, string>> = {
  'work.weekend_days': 'weekend_days',
  'work.week_start': 'week_start',
  'work.weekly_hours': 'weekly_hours',
  'payroll.late_deduction': 'late',
  'payroll.late_allowance_minutes': 'late',
  'payroll.overtime_day_hours': 'overtime_day',
  'payroll.overtime_whole_formula': 'overtime_formula',
  'payroll.attendance_source': 'sheet_payroll',
  'payroll.early_leave_deduction': 'sheet',
  'payroll.short_hours_deduction': 'sheet',
  'payroll.missing_punch_deduction': 'sheet',
  'payroll.attendance_difference_recovery': 'sheet_payroll',
  'time.sheet_open_exceptions': 'sheet',
  'time.sheet_close_day': 'sheet',
  'time.late_rounding_minutes': 'late_rounding',
  'time.short_absence_month_minutes': 'short_absence',
  'time.short_absence_over_limit': 'short_absence',
  'time.overtime_time_off_valid_days': 'time_off',
  'time.punch_reminder.before_start_minutes': 'punch_reminder',
  'time.punch_reminder.before_late_minutes': 'punch_reminder',
  'time.punch_reminder.before_end_minutes': 'punch_reminder',
  'time.punch_reminder.after_end_minutes': 'punch_reminder',
  'time.notify_on_publish': 'roster_notify',
  'work.ramadan_ranges': 'ramadan',
  'payroll.cash_exemption_reference': 'cash_exemption',
  'payroll.cash_exemption_date': 'cash_exemption',
  'leave.sick_paper_less_chosen': 'sick_paper',
  'leave.annual_carry_over_max_days': 'carry_over',
  'leave.annual_availability': 'annual_availability',
  'leave.request_max_past_days': 'request_window',
  'leave.request_max_future_days': 'request_window',
  'leave.balance_year': 'balance_year',
  'leave.balance_year_start': 'balance_year',
  'leave.annual_year_end': 'carry_over',
  'leave.half_day_enabled': 'half_day',
  'leave.return_confirmation_required': 'leave_return',
  'leave.return_confirmation_types': 'leave_return',
  'leave.follow_up_days': 'leave_return',
  'security.session_idle_minutes': 'session',
  'security.session_absolute_minutes': 'session',
  'security.mfa_policy': 'mfa',
  'security.password_min_length': 'password',
  'alerts.lead_days': 'alerts',
  'alerts.custody_ack_days': 'alerts',
  'alerts.approval_pending_days': 'alerts',
  'approvals.remind_before_days': 'alerts',
  'alerts.disabled_kinds': 'alerts',
  'today.show_birthdays': 'today',
  'discipline.statement_window_days': 'statement_window',
  'discipline.violation_expiry_days': 'violation_expiry',
  'discipline.tell_by_task': 'violation_telling',
  'custody.objection_days': 'custody_objection',
  'general.timezone': 'timezone',
  'display.calendar': 'display',
  'display.digits': 'display',
};

/** Recently opened sections (spec 08 §1): this browser only, a convenience — never required. */
const RECENT_KEY = 'datropix.settings.recent';
const RECENT_MAX = 5;

/** Pages without a card of their own that stand there too, for who may read `of`. */
export const RECENT_PAGES = { SOCIAL_INSURANCE: { of: 'PAY_COMPONENTS', href: `${S}/social-insurance` } } as const satisfies Record<string, { of: HubCard; href: string }>;
export type RecentPage = keyof typeof RECENT_PAGES;
export const isRecentPage = (key: unknown): key is RecentPage => typeof key === 'string' && Object.hasOwn(RECENT_PAGES, key);

export function readRecent(): Array<HubCard | RecentPage> {
  try {
    const raw = window.localStorage.getItem(RECENT_KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed.filter((item): item is HubCard | RecentPage => BY_SECTION.has(item) || isRecentPage(item)) : [];
  } catch {
    return [];
  }
}

export function rememberRecent(section: HubCard | RecentPage): void {
  try {
    const next = [section, ...readRecent().filter((item) => item !== section)].slice(0, RECENT_MAX);
    window.localStorage.setItem(RECENT_KEY, JSON.stringify(next));
  } catch {
    // Private mode / blocked storage: the list simply stays empty.
  }
}
