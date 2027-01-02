import type { Schemas } from '@datropix/api-client';

// Synthetic data only (CONSTRAINTS rule 21): invented names and numbers.

export function legalEntity(overrides: Partial<Schemas['LegalEntity']> = {}): Schemas['LegalEntity'] {
  return {
    id: '11111111-1111-4111-8111-111111111111',
    name_ar: 'شركة تجريبية للتجارة',
    name_en: 'Demo Trading Co.',
    status: 'ACTIVE',
    unified_number: '7000000001',
    cr_number: '1010000001',
    cr_confirmed_on: null,
    mhrsd_office_code: null,
    mhrsd_sequence: null,
    mhrsd_establishment_no: null,
    gosi_registration_no: '500000001',
    muqeem_establishment_no: null,
    payroll_bank_sarie_id: null,
    payroll_iban_last4: null,
    address_building_no: null,
    address_street: null,
    address_district: null,
    address_city: null,
    address_postal_code: null,
    address_additional_no: null,
    address_short: null,
    created_at: '2026-12-01T09:00:00.000Z',
    updated_at: '2026-12-01T09:00:00.000Z',
    ...overrides,
  };
}

export function page<T>(items: T[], nextCursor: string | null = null) {
  return { items, page: { has_more: nextCursor !== null, next_cursor: nextCursor } };
}

export function setting(
  key: string,
  group: Schemas['SettingGroup'],
  value_type: Schemas['ValueType'],
  value: unknown,
  default_value: unknown = value,
): Schemas['SettingView'] {
  return {
    key,
    group,
    value_type,
    value,
    default_value,
    is_default: JSON.stringify(value) === JSON.stringify(default_value),
    // T-0146 meta (contract 5cac5adf): an admin fixture may change every key; never changed yet.
    can_change: true,
    changed_at: null,
    changed_by: null,
  };
}

/** Every key of contract `updateCompanySettings` with its documented default. */
export function allSettings(): Schemas['SettingView'][] {
  return [
    setting('general.timezone', 'GENERAL', 'STRING', 'Asia/Riyadh'),
    setting('general.currency', 'GENERAL', 'STRING', 'SAR'),
    setting('general.default_language', 'GENERAL', 'STRING', 'ar'),
    setting('display.calendar', 'DATES', 'STRING', 'BOTH', 'BOTH'),
    setting('display.digits', 'DATES', 'STRING', 'WESTERN'),
    setting('work.week_start', 'WORK_DAYS', 'INTEGER', 7),
    setting('work.weekend_days', 'WORK_DAYS', 'INTEGER_LIST', [5, 6]),
    setting('work.weekly_hours', 'WORK_DAYS', 'INTEGER', 40, 48),
    setting('security.session_idle_minutes', 'SECURITY', 'INTEGER', 30),
    setting('security.session_absolute_minutes', 'SECURITY', 'INTEGER', 720),
    setting('security.mfa_policy', 'SECURITY', 'STRING', 'ADMINS'),
    setting('security.password_min_length', 'SECURITY', 'INTEGER', 12),
    // The other groups (backend tenancy SETTINGS, T-0146): every key the server can return.
    setting('leave.annual_carry_over_max_days', 'LEAVE', 'INTEGER', 30),
    setting('payroll.cash_exemption_reference', 'PAYROLL', 'STRING', ''),
    setting('payroll.cash_exemption_date', 'PAYROLL', 'STRING', ''),
    setting('leave.sick_paper_less_chosen', 'LEAVE', 'BOOLEAN', false),
    setting('leave.balance_year', 'LEAVE', 'STRING', 'JOINING_DATE'),
    setting('leave.balance_year_start', 'LEAVE', 'STRING', '01-01'),
    setting('leave.annual_year_end', 'LEAVE', 'STRING', 'CARRY_UP_TO'),
    setting('leave.annual_availability', 'LEAVE', 'STRING', 'ACCRUED'),
    setting('leave.request_max_past_days', 'LEAVE', 'INTEGER', -1),
    setting('leave.request_max_future_days', 'LEAVE', 'INTEGER', -1),
    setting('leave.half_day_enabled', 'LEAVE', 'BOOLEAN', false),
    setting('leave.return_confirmation_required', 'LEAVE', 'BOOLEAN', true),
    setting('leave.return_confirmation_types', 'LEAVE', 'STRING_LIST', ['ANNUAL']),
    setting('leave.follow_up_days', 'LEAVE', 'INTEGER', 2),
    setting('today.show_birthdays', 'TODAY', 'BOOLEAN', false),
    setting('payroll.late_deduction', 'ATTENDANCE', 'STRING', 'NONE'),
    setting('payroll.late_allowance_minutes', 'ATTENDANCE', 'INTEGER', 0),
    setting('payroll.attendance_source', 'ATTENDANCE', 'STRING', 'CONFIRMED_SHEET'),
    setting('payroll.early_leave_deduction', 'ATTENDANCE', 'STRING', 'UNSET'),
    setting('payroll.short_hours_deduction', 'ATTENDANCE', 'STRING', 'UNSET'),
    setting('payroll.missing_punch_deduction', 'ATTENDANCE', 'STRING', 'UNSET'),
    setting('payroll.attendance_difference_recovery', 'ATTENDANCE', 'STRING', 'ONE_BY_ONE'),
    setting('time.sheet_open_exceptions', 'ATTENDANCE', 'STRING', 'WARN'),
    setting('time.sheet_close_day', 'ATTENDANCE', 'STRING', 'MONTH_END'),
    setting('time.late_rounding_minutes', 'ATTENDANCE', 'INTEGER', 0),
    setting('time.short_absence_month_minutes', 'ATTENDANCE', 'INTEGER', 0),
    setting('time.short_absence_over_limit', 'ATTENDANCE', 'STRING', 'WARN'),
    setting('time.overtime_time_off_valid_days', 'ATTENDANCE', 'INTEGER', 90),
    setting('time.punch_reminder.before_start_minutes', 'ATTENDANCE', 'INTEGER', 0),
    setting('time.punch_reminder.before_late_minutes', 'ATTENDANCE', 'INTEGER', 0),
    setting('time.punch_reminder.before_end_minutes', 'ATTENDANCE', 'INTEGER', 0),
    setting('time.punch_reminder.after_end_minutes', 'ATTENDANCE', 'INTEGER', 0),
    setting('alerts.lead_days', 'ALERTS', 'INTEGER_LIST', [60, 30, 7]),
    setting('alerts.custody_ack_days', 'ALERTS', 'INTEGER', 3),
    setting('alerts.approval_pending_days', 'ALERTS', 'INTEGER', 3),
    setting('approvals.remind_before_days', 'ALERTS', 'INTEGER', 1),
    setting('alerts.disabled_kinds', 'ALERTS', 'STRING_LIST', []),
    setting('discipline.statement_window_days', 'DISCIPLINE', 'INTEGER', 5),
    setting('discipline.violation_expiry_days', 'DISCIPLINE', 'INTEGER', 180),
    setting('discipline.tell_by_task', 'DISCIPLINE', 'BOOLEAN', false),
    setting('custody.objection_days', 'DISCIPLINE', 'INTEGER', 30),
    // T-0144 keys (T-0158: notify moved to ATTENDANCE).
    setting('work.ramadan_ranges', 'WORK_DAYS', 'STRING_LIST', []),
    setting('time.notify_on_publish', 'ATTENDANCE', 'BOOLEAN', true),
    setting('setup.checklist_hidden', 'SETUP', 'BOOLEAN', false),
  ];
}

/**
 * An audit `before`/`after` object. The contract declares them as plain `object`, which the generator
 * types as `Record<string, never>`; the server sends any JSON values there.
 */
export function fields(values: Record<string, unknown>): Schemas['AuditEventView']['before'] {
  return values as unknown as Schemas['AuditEventView']['before'];
}

export function auditEvent(overrides: Partial<Schemas['AuditEventView']> = {}): Schemas['AuditEventView'] {
  return {
    id: '22222222-2222-4222-8222-222222222222',
    occurred_at: '2026-12-09T06:14:05.000Z',
    actor_kind: 'USER',
    actor_user_id: '33333333-3333-4333-8333-333333333333',
    action: 'tenancy.legal_entity.update',
    entity_type: 'legal_entity',
    entity_id: '11111111-1111-4111-8111-111111111111',
    before: fields({ name_en: 'Demo Trading' }),
    after: fields({ name_en: 'Demo Trading Co.' }),
    has_encrypted_values: false,
    request_id: '44444444-4444-4444-8444-444444444444',
    ip: null,
    actor_employee: null,
    subject_employee: null,
    ...overrides,
  };
}

/** The loan policy as every company has it before it changes anything (backend `tenancy::settings`). Amounts in halalas. */
export function loanSettings(changed: Readonly<Record<string, unknown>> = {}): Schemas['SettingView'][] {
  const defaults: ReadonlyArray<[string, Schemas['ValueType'], unknown]> = [
    ['loans.min_amount', 'INTEGER', 100],
    ['loans.max_amount', 'INTEGER', 1_000_000_000],
    ['loans.max_wage_multiple', 'INTEGER', 0],
    ['loans.wage_basis', 'STRING', 'FULL_WAGE'],
    ['loans.max_installments', 'INTEGER', 120],
    ['loans.min_service_months', 'INTEGER', 0],
    ['loans.one_active', 'BOOLEAN', false],
    ['loans.max_installment_pct', 'INTEGER', 10],
    ['loans.block_on_probation', 'BOOLEAN', false],
    ['loans.max_postpones_per_year', 'INTEGER', 2],
    ['loans.advance_enabled', 'BOOLEAN', true],
  ];
  return defaults.map(([key, type, value]) => setting(key, 'LOANS', type, key in changed ? changed[key] : value, value));
}
