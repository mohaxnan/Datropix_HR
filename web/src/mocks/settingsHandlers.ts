import type { Schemas } from '@datropix/api-client';
import { LAW, aboveLaw, belowLaw } from '@/modules/settings/eosRulesModel';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { LoanEntitiesMock } from './loanEntityHandlers';
import { PUNCH_REMINDER_KEYS } from '@/modules/settings/settingsModel';

type SettingView = Schemas['SettingView'];

/** Synthetic company settings (backend tenancy SETTINGS defaults; two keys changed). Mock mode only. */
function defaults(): SettingView[] {
  const row = (
    key: string,
    group: Schemas['SettingGroup'],
    value_type: Schemas['ValueType'],
    value: unknown,
    default_value: unknown = value,
  ): SettingView => ({
    key,
    group,
    value_type,
    value,
    default_value,
    is_default: JSON.stringify(value) === JSON.stringify(default_value),
    can_change: true,
    changed_at: JSON.stringify(value) === JSON.stringify(default_value) ? null : '2026-12-03T07:00:00Z',
    changed_by: null,
  });
  return [
    row('general.timezone', 'GENERAL', 'STRING', 'Asia/Riyadh'),
    row('general.currency', 'GENERAL', 'STRING', 'SAR'),
    row('general.default_language', 'GENERAL', 'STRING', 'ar'),
    row('display.calendar', 'DATES', 'STRING', 'BOTH'),
    row('display.digits', 'DATES', 'STRING', 'WESTERN'),
    row('work.week_start', 'WORK_DAYS', 'INTEGER', 7),
    row('work.weekend_days', 'WORK_DAYS', 'INTEGER_LIST', [5, 6]),
    row('work.weekly_hours', 'WORK_DAYS', 'INTEGER', 40, 48),
    row('security.session_idle_minutes', 'SECURITY', 'INTEGER', 30),
    row('security.session_absolute_minutes', 'SECURITY', 'INTEGER', 720),
    row('security.mfa_policy', 'SECURITY', 'STRING', 'ADMINS'),
    row('security.password_min_length', 'SECURITY', 'INTEGER', 12),
    row('leave.annual_carry_over_max_days', 'LEAVE', 'INTEGER', 30),
    row('payroll.cash_exemption_reference', 'PAYROLL', 'STRING', ''),
    row('payroll.cash_exemption_date', 'PAYROLL', 'STRING', ''),
    row('leave.sick_paper_less_chosen', 'LEAVE', 'BOOLEAN', false),
    row('leave.balance_year', 'LEAVE', 'STRING', 'JOINING_DATE'),
    row('leave.balance_year_start', 'LEAVE', 'STRING', '01-01'),
    row('leave.annual_year_end', 'LEAVE', 'STRING', 'CARRY_UP_TO'),
    row('leave.annual_availability', 'LEAVE', 'STRING', 'ACCRUED'),
    row('leave.request_max_past_days', 'LEAVE', 'INTEGER', -1),
    row('leave.request_max_future_days', 'LEAVE', 'INTEGER', -1),
    row('leave.half_day_enabled', 'LEAVE', 'BOOLEAN', false),
    row('leave.return_confirmation_required', 'LEAVE', 'BOOLEAN', true),
    row('leave.return_confirmation_types', 'LEAVE', 'STRING_LIST', ['ANNUAL']),
    row('leave.follow_up_days', 'LEAVE', 'INTEGER', 2),
    row('today.show_birthdays', 'TODAY', 'BOOLEAN', false),
    row('payroll.late_deduction', 'ATTENDANCE', 'STRING', 'MINUTE_RATE', 'NONE'),
    row('payroll.late_allowance_minutes', 'ATTENDANCE', 'INTEGER', 0),
    row('payroll.overtime_day_hours', 'PAYROLL', 'STRING', 'EIGHT_OR_CONTRACT'),
    row('payroll.overtime_whole_formula', 'PAYROLL', 'BOOLEAN', false),
    row('payroll.receipt_reminder_days', 'PAYROLL', 'INTEGER', 3),
    row('payroll.attendance_source', 'ATTENDANCE', 'STRING', 'CONFIRMED_SHEET'),
    row('payroll.early_leave_deduction', 'ATTENDANCE', 'STRING', 'UNSET'),
    row('payroll.short_hours_deduction', 'ATTENDANCE', 'STRING', 'UNSET'),
    row('payroll.missing_punch_deduction', 'ATTENDANCE', 'STRING', 'UNSET'),
    row('payroll.attendance_difference_recovery', 'ATTENDANCE', 'STRING', 'ONE_BY_ONE'),
    row('time.sheet_open_exceptions', 'ATTENDANCE', 'STRING', 'WARN'),
    row('time.sheet_close_day', 'ATTENDANCE', 'STRING', 'MONTH_END'),
    row('time.late_rounding_minutes', 'ATTENDANCE', 'INTEGER', 0),
    row('time.short_absence_month_minutes', 'ATTENDANCE', 'INTEGER', 0),
    row('time.short_absence_over_limit', 'ATTENDANCE', 'STRING', 'WARN'),
    row('time.overtime_time_off_valid_days', 'ATTENDANCE', 'INTEGER', 90),
    // Self check-in (T-0242 S2 / S3 / S4).
    row('time.self_punch.enabled', 'ATTENDANCE', 'BOOLEAN', false),
    row('time.self_punch.max_accuracy_m', 'ATTENDANCE', 'INTEGER', 100),
    row('time.punch.position.retention_days', 'ATTENDANCE', 'INTEGER', 180),
    // Punch reminders (T-0265).
    row('time.punch_reminder.before_start_minutes', 'ATTENDANCE', 'INTEGER', 0),
    row('time.punch_reminder.before_late_minutes', 'ATTENDANCE', 'INTEGER', 0),
    row('time.punch_reminder.before_end_minutes', 'ATTENDANCE', 'INTEGER', 0),
    row('time.punch_reminder.after_end_minutes', 'ATTENDANCE', 'INTEGER', 0),
    row('time.device_binding.mode', 'ATTENDANCE', 'STRING', 'OFF'),
    row('privacy.contact', 'GENERAL', 'STRING', ''),
    row('privacy.dpo_contact', 'GENERAL', 'STRING', ''),
    // The loan policy (T-0154).
    row('loans.min_amount', 'LOANS', 'INTEGER', 100),
    row('loans.max_amount', 'LOANS', 'INTEGER', 1_000_000_000),
    row('loans.max_wage_multiple', 'LOANS', 'INTEGER', 3, 0),
    row('loans.max_installments', 'LOANS', 'INTEGER', 120),
    row('loans.min_service_months', 'LOANS', 'INTEGER', 0),
    row('loans.one_active', 'LOANS', 'BOOLEAN', false),
    row('loans.max_installment_pct', 'LOANS', 'INTEGER', 10),
    row('loans.block_on_probation', 'LOANS', 'BOOLEAN', false),
    row('loans.max_postpones_per_year', 'LOANS', 'INTEGER', 2),
    row('loans.wage_basis', 'LOANS', 'STRING', 'FULL_WAGE'),
    row('loans.advance_enabled', 'LOANS', 'BOOLEAN', true),
    row('alerts.lead_days', 'ALERTS', 'INTEGER_LIST', [60, 30, 7]),
    row('alerts.custody_ack_days', 'ALERTS', 'INTEGER', 3),
    row('alerts.approval_pending_days', 'ALERTS', 'INTEGER', 3),
    row('approvals.remind_before_days', 'ALERTS', 'INTEGER', 1),
    row('alerts.disabled_kinds', 'ALERTS', 'STRING_LIST', []),
    row('discipline.statement_window_days', 'DISCIPLINE', 'INTEGER', 5),
    row('discipline.violation_expiry_days', 'DISCIPLINE', 'INTEGER', 180),
    row('discipline.tell_by_task', 'DISCIPLINE', 'BOOLEAN', false),
    row('custody.objection_days', 'DISCIPLINE', 'INTEGER', 30),
    row('setup.checklist_hidden', 'SETUP', 'BOOLEAN', false),
  ];
}

const SECTIONS: Schemas['SettingsSection'][] = [
  'COMPANY', 'ORG', 'POSITIONS', 'GENERAL', 'CALENDAR', 'PATTERNS', 'ATTENDANCE', 'LEAVE', 'PAYROLL',
  'PAY_COMPONENTS', 'EOS', 'LOANS', 'REQUEST_TYPES', 'DISCIPLINE', 'LETTERS', 'CUSTODY', 'USERS', 'ROLES', 'SECURITY',
  'ALERTS', 'AUDIT',
];

/** The server completes the reasons of leaving of an older version when it reads it: always all of them. */
const EOS_RULES: Schemas['EosRules'] = LAW;

const WINDOW_KEYS = new Set(['leave.request_max_past_days', 'leave.request_max_future_days']);

/**
 * T-0253, like tenancy `HALF_DAY_ATTENDANCE_READY`: until attendance and payroll read a half-day leave (S2), the server
 * refuses `leave.half_day_enabled` = true with 400 `changes[i].value` HALF_DAY_NEEDS_S2. Off and reset stay allowed.
 */
const HALF_DAY_ATTENDANCE_READY: boolean = false;

/** As `gosi::carry_commission` and `name_next_entered` read them; by regime, newest first. */
function withCommission(rates: ReadonlyArray<Schemas['GosiRate']>): Array<Schemas['GosiRate']> {
  return rates.map((rate) => {
    const entered = rates.filter((one) => one.regime === rate.regime && !one.needs_verification);
    const says = rate.needs_verification ? entered.find(({ effective_from }) => effective_from <= rate.effective_from) : rate;
    return { ...rate, counts_commission: says?.counts_commission ?? false, next_entered_from: entered.findLast(({ effective_from }) => effective_from > rate.effective_from)?.effective_from ?? null };
  });
}

/** Settings hub, setup checklist, company settings, GOSI rates and EOS rules (T-0146w). */
export function createSettingsHandlers({ loans, payItems }: { /** Reads the loan policy of these settings. */ loans?: { advanceEnabled: boolean; entities: LoanEntitiesMock }; /** Told whether whole formulas of overtime can be written. */ payItems?: { wholeFormula: boolean } } = {}): RequestHandler[] {
  let eosRules: Schemas['EosRulesVersion'][] = [{ id: '00000000-0000-4000-8000-0000000000e0', effective_from: '2005-01-01', rules: EOS_RULES, below_law: [], above_law: [], used_by: { drafts: 2, sent: 1, confirmed: 0, paid: 3 }, needs_verification: true, created_at: '2026-01-01T00:00:00Z' }];
  let settings = defaults();
  const tellOthers = () => {
    const value = (key: string) => settings.find((s) => s.key === key)?.value;
    if (payItems) payItems.wholeFormula = value('payroll.overtime_whole_formula') === true;
    if (!loans) return;
    loans.advanceEnabled = value('loans.advance_enabled') === true;
    Object.assign(loans.entities.company, {
      max_wage_multiple: value('loans.max_wage_multiple'),
      wage_basis: value('loans.wage_basis'),
      one_active: value('loans.one_active'),
    });
  };
  tellOthers();
  let gosiRates: Schemas['GosiRate'][] = (
    [
      ['SAUDI_LEGACY', 975, 1175],
      ['SAUDI_NEW', 975, 1175],
      ['NON_SAUDI', 0, 200],
    ] as const
  ).map(([regime, employee, employer], index) => ({
    id: `00000000-0000-4000-8000-00000000000${index}`,
    regime,
    effective_from: '2024-07-03',
    employee_rate_bp: employee,
    employer_rate_bp: employer,
    min_wage: 150000,
    max_wage: 4500000,
    counts_commission: false,
    needs_verification: true,
    next_entered_from: null,
    note: null,
    // What the rates of a Saudi are made of; the other one was entered without a split.
    ...(regime === 'NON_SAUDI'
      ? {}
      : {
          branches: [
            { branch: 'ANNUITIES' as const, employee_rate_bp: 900, employer_rate_bp: 900 },
            { branch: 'SANED' as const, employee_rate_bp: 75, employer_rate_bp: 75 },
            { branch: 'HAZARDS' as const, employee_rate_bp: 0, employer_rate_bp: 200 },
          ],
        }),
    created_at: '2026-01-01T00:00:00Z',
  }));
  return [
    http.get('*/v1/tenancy/settings', () => HttpResponse.json({ settings })),
    http.patch('*/v1/tenancy/settings', async ({ request }) => {
      const { changes } = (await request.json()) as { changes: Array<{ key: string; value?: unknown }> };
      // The range checks the screens rely on (tenancy `int_in`): the leave request window, -1 (no limit) to 3650; the
      // punch reminders, 0 (off) to 120.
      const problems = changes.flatMap((change, index) => {
        if (change.key === 'leave.half_day_enabled' && change.value === true && !HALF_DAY_ATTENDANCE_READY) {
          return [{ field: `changes[${index}].value`, code: 'HALF_DAY_NEEDS_S2' }];
        }
        if (change.key === 'leave.follow_up_days' && typeof change.value === 'number' && (change.value < 0 || change.value > 30)) {
          return [{ field: `changes[${index}].value`, code: 'OUT_OF_RANGE' }];
        }
        const reminder = PUNCH_REMINDER_KEYS.has(change.key);
        if ((!WINDOW_KEYS.has(change.key) && !reminder) || change.value === null || change.value === undefined) return [];
        if (typeof change.value !== 'number' || !Number.isInteger(change.value)) return [{ field: `changes[${index}].value`, code: 'INVALID_VALUE' }];
        const [min, max] = reminder ? [0, 120] : [-1, 3650];
        return change.value < min || change.value > max ? [{ field: `changes[${index}].value`, code: 'OUT_OF_RANGE' }] : [];
      });
      if (problems.length > 0) {
        return HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'invalid', request_id: null, details: problems } }, { status: 400 });
      }
      settings = settings.map((s) => {
        const change = changes.find((c) => c.key === s.key);
        if (!change) return s;
        const isDefault = change.value === null || change.value === undefined;
        return {
          ...s,
          value: isDefault ? s.default_value : change.value,
          is_default: isDefault,
          changed_at: new Date().toISOString(),
        };
      });
      tellOthers();
      return HttpResponse.json({ settings });
    }),
    http.get('*/v1/settings/hub', () => {
      const changed = (groups: string[]) => settings.filter((s) => groups.includes(s.group) && !s.is_default).length;
      const keyGroups: Partial<Record<Schemas['SettingsSection'], string[]>> = {
        GENERAL: ['GENERAL', 'DATES'],
        CALENDAR: ['WORK_DAYS'],
        ATTENDANCE: ['ATTENDANCE'],
        LEAVE: ['LEAVE'],
        PAYROLL: ['PAYROLL'],
        LOANS: ['LOANS'],
        DISCIPLINE: ['DISCIPLINE'],
        SECURITY: ['SECURITY'],
        ALERTS: ['ALERTS', 'TODAY'],
      };
      return HttpResponse.json({
        sections: SECTIONS.map((section) => ({
          section,
          can_change: true,
          changed_count: keyGroups[section] ? changed(keyGroups[section]) : null,
          last_changed_at: keyGroups[section] && changed(keyGroups[section]) > 0 ? '2026-12-03T07:00:00Z' : null,
          last_changed_by: null,
          list_count: section === 'ORG' ? 6 : section === 'POSITIONS' ? 12 : null,
        })),
      });
    }),
    http.get('*/v1/settings/setup', () =>
      HttpResponse.json({
        hidden: settings.find((s) => s.key === 'setup.checklist_hidden')?.value === true,
        steps: [
          { step: 'COMPANY_PROFILE', section: 'COMPANY', done: true },
          { step: 'WORK_WEEK', section: 'CALENDAR', done: true },
          { step: 'HOLIDAYS', section: 'CALENDAR', done: false },
          { step: 'ORG_STRUCTURE', section: 'ORG', done: true },
          { step: 'DEFAULT_PATTERN', section: 'PATTERNS', done: false },
          { step: 'LEAVE_TYPES', section: 'LEAVE', done: false },
          { step: 'PAY_COMPONENTS', section: 'PAY_COMPONENTS', done: true },
          { step: 'USERS_AND_ROLES', section: 'ROLES', done: true },
          { step: 'ADMIN_MFA', section: 'SECURITY', done: true },
        ],
      }),
    ),
    http.get('*/v1/payroll/gosi-rates', () => HttpResponse.json({ items: withCommission(gosiRates) })),
    http.post('*/v1/payroll/gosi-rates', async ({ request }) => {
      const input = (await request.json()) as Schemas['GosiRateInput'];
      if (gosiRates.some(({ regime, effective_from }) => regime === input.regime && effective_from === input.effective_from)) {
        return HttpResponse.json(
          { error: { code: 'CONFLICT', message: 'mock', request_id: 'mock', details: [{ field: 'effective_from', code: 'DUPLICATE' }] } },
          { status: 409 },
        );
      }
      const created: Schemas['GosiRate'] = { ...input, counts_commission: input.counts_commission ?? withCommission(gosiRates).find(({ regime, effective_from }) => regime === input.regime && effective_from <= input.effective_from)?.counts_commission ?? false, next_entered_from: null, note: input.note ?? null, id: crypto.randomUUID(), needs_verification: false, created_at: new Date().toISOString() };
      gosiRates = [created, ...gosiRates].sort((a, b) => a.regime.localeCompare(b.regime) || b.effective_from.localeCompare(a.effective_from));
      return HttpResponse.json(withCommission(gosiRates).find(({ id }) => id === created.id), { status: 201 });
    }),
    http.get('*/v1/eos/rules', () => HttpResponse.json({ items: eosRules })),
    http.post('*/v1/eos/rules', async ({ request }) => {
      const input = (await request.json()) as Schemas['EosRulesInput'];
      const refuse = (status: number, code: string, details: Array<{ field: string; code: string }>) => HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock', details } }, { status });
      const below = belowLaw(input.rules);
      if (below.length > 0) return refuse(400, 'VALIDATION_FAILED', below.map((field) => ({ field: `rules.${field}`, code: 'BELOW_LEGAL_MINIMUM' })));
      const reason = input.correction_reason?.trim();
      const added = { effective_from: input.effective_from, rules: input.rules, id: crypto.randomUUID(), below_law: [], above_law: aboveLaw(input.rules), used_by: { drafts: 0, sent: 0, confirmed: 0, paid: 0 }, needs_verification: false, created_at: new Date().toISOString() };
      if (input.replaces_id) {
        const old = eosRules.find((one) => one.id === input.replaces_id);
        if (!old) return refuse(400, 'VALIDATION_FAILED', [{ field: 'replaces_id', code: 'NOT_FOUND' }]);
        if (!reason || reason.length < 10 || reason.length > 500) return refuse(400, 'VALIDATION_FAILED', [{ field: 'correction_reason', code: reason ? 'LENGTH' : 'REQUIRED' }]);
        if (old.effective_from !== input.effective_from) return refuse(400, 'VALIDATION_FAILED', [{ field: 'effective_from', code: 'DAY_MISMATCH' }]);
        if (old.replaced_by_id) return refuse(409, 'CONFLICT', [{ field: 'replaces_id', code: 'REPLACED' }]);
        const correction: Schemas['EosRulesVersion'] = { ...added, replaces_id: old.id, correction_reason: reason };
        eosRules = eosRules.flatMap((one) => (one.id === old.id ? [{ ...one, replaced_by_id: correction.id }, correction] : [one]));
        return HttpResponse.json(correction, { status: 201 });
      }
      if (reason) return refuse(400, 'VALIDATION_FAILED', [{ field: 'correction_reason', code: 'NOT_ALLOWED' }]);
      if (eosRules.some((one) => one.effective_from === input.effective_from)) return refuse(409, 'CONFLICT', [{ field: 'effective_from', code: 'DUPLICATE' }]);
      const created: Schemas['EosRulesVersion'] = added;
      eosRules = [...eosRules, created].sort((a, b) => a.effective_from.localeCompare(b.effective_from));
      return HttpResponse.json(created, { status: 201 });
    }),
  ];
}
