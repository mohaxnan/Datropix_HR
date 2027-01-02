import type { Schemas } from '@datropix/api-client';
import { daysBetween as daysFromTo, isCivilDate, todayCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';

/**
 * Pure rules of the attendance policies screens (T-0237): a policy ↔ its form, what the form itself can tell, the
 * server's refusals as sentences, the new order after a move. The server decides again on every call.
 */

export type TimePolicy = Schemas['TimePolicy'];
export type TimePolicyKind = Schemas['TimePolicyKind'];
export type TimePolicyInput = Schemas['TimePolicyInput'];
export type OvertimeRules = Schemas['OvertimeRules'];
export type OvertimeRate = Schemas['OvertimeRate'];
export type ExcuseRules = Schemas['ExcuseRules'];
export type ExcuseKind = Schemas['ExcuseKind'];
export type ExcuseReasons = Schemas['ExcuseReasons'];
export type ExcuseReasonLimits = Schemas['ExcuseReasonLimits'];
export type PunchCorrectionRules = Schemas['PunchCorrectionRules'];
export type EffectiveTimePolicies = Schemas['EffectiveTimePolicies'];
export type OvertimePolicyProblem = Schemas['OvertimePolicyProblem'];
export type OvertimeRequestPolicy = Schemas['OvertimeRequestPolicy'];
export type PunchLocationRules = Schemas['PunchLocationRules'];
export type PunchLocationMode = Schemas['PunchLocationMode'];
export type PunchChannel = Schemas['PunchChannel'];
export type TimePolicyConflicts = Schemas['TimePolicyConflicts'];
export type TimePolicyConflict = Schemas['TimePolicyConflict'];

/** The tabs of the policies page. PUNCH_LOCATION (T-0242) is listed on the punch places page instead. */
export const POLICY_KINDS: readonly TimePolicyKind[] = ['OVERTIME', 'EXCUSE', 'PUNCH_CORRECTION'];
/** The five location policies (T-0242 §2), in the order the form offers them. */
export const PUNCH_LOCATION_MODES: readonly PunchLocationMode[] = ['SCHEDULE', 'ANY_COMPANY_LOCATION', 'LOCATION_GROUP', 'ANYWHERE', 'BLOCKED'];
/** Channel order of the contract; a new policy starts with the phone only (web off, Owner O2). */
export const PUNCH_CHANNELS: readonly PunchChannel[] = ['MOBILE', 'WEB'];
export const OVERTIME_RATES: readonly OvertimeRate[] = ['NORMAL', 'DOUBLE', 'CUSTOM'];

/**
 * Whether saving, changing or deleting a policy of the kind also changes what is counted for earlier days (q897-1).
 * A policy has no start date: the server reads the policies as they are saved at the moment it asks.
 * - OVERTIME: yes. Payroll takes the hourly rate of the employee's policy when a run is calculated, for the whole
 *   month of the run, so a run that is not locked yet prices earlier days with what is saved now; a confirmed
 *   attendance sheet keeps minutes, not the rate. A locked run is not calculated again.
 * - EXCUSE and PUNCH_CORRECTION: no. They are read only when a request is previewed or sent; a request already sent
 *   is not checked again. The one exception, the whole lateness of an excuse policy, has a start day of its own and
 *   says what it changes at its field (`latenessNotes`).
 * - PUNCH_LOCATION: no. It is read at the moment of a punch.
 */
export function countsForEarlierDays(kind: TimePolicyKind): boolean {
  return kind === 'OVERTIME';
}
export const EXCUSE_KINDS: readonly ExcuseKind[] = ['FULL_DAY', 'LATE_ARRIVAL', 'EARLY_LEAVE', 'MID_DAY'];
export const EXCUSE_REASONS: readonly ExcuseReasons[] = ['PERSONAL_AND_WORK', 'PERSONAL_ONLY', 'WORK_ONLY'];
export const REASON_LIMITS = ['monthly_requests', 'monthly_minutes', 'daily_minutes', 'past_days'] as const;
export type ReasonLimit = (typeof REASON_LIMITS)[number];
export const OVERTIME_LIMITS = ['daily_minutes', 'weekly_minutes', 'monthly_minutes'] as const;
export type OvertimeLimit = (typeof OVERTIME_LIMITS)[number];

/** Basis points of the legal minimum (Labor Law Art. 107: the hourly wage plus half the hourly basic) and the ceiling. */
export const LEGAL_MINIMUM_BP = 15_000;
export const MAX_MULTIPLIER_BP = 50_000;
export const RATE_BP: Readonly<Record<Exclude<OvertimeRate, 'CUSTOM'>, number>> = { NORMAL: 15_000, DOUBLE: 20_000 };
export const NAME_MAX = 100;
/** How far from today the start day of the whole lateness may be, in days (server: MAX_LATENESS_DAYS). */
export const LATENESS_DAYS_MAX = 366;
/** The company setting of how long time off earned by overtime may be used (T-0237). */
export const TIME_OFF_DAYS_KEY = 'time.overtime_time_off_valid_days';
export const TIME_OFF_DAYS = { min: 1, max: 365, fallback: 90 } as const;

/** Ranges of the contract, in the unit of the field (minutes, requests or days). */
export const RANGES = {
  overtime: { daily_minutes: 1440, weekly_minutes: 10_080, monthly_minutes: 44_640 },
  reason: { monthly_requests: [1, 100], monthly_minutes: [1, 44_640], daily_minutes: [1, 1440], past_days: [0, 365] },
  correction: { monthly_requests: [1, 100], submit_within_days: [0, 365] },
} as const;

export type ReasonLimitsForm = Record<ReasonLimit, string>;

/** Every number is text as typed; durations are hours ("10") or hours:minutes ("10:30"). */
export interface PolicyForm {
  name: string;
  applies_to_all: boolean;
  org_unit_ids: string[];
  employee_ids: string[];
  /** Employee groups (T-0237 slice 2): whoever the group's rules name on the date asked about. */
  group_ids: string[];
  money: boolean;
  rate: OvertimeRate;
  /** The custom multiplier as typed, e.g. "1.75". */
  custom: string;
  time_off: boolean;
  limits: boolean;
  overtime_limits: Record<OvertimeLimit, string>;
  two_punches: boolean;
  full_shift: boolean;
  kinds: ExcuseKind[];
  reasons: ExcuseReasons;
  personal: ReasonLimitsForm;
  work: ReasonLimitsForm;
  whole_lateness: boolean;
  /** The first work day the whole lateness counts on; '' = not chosen. */
  whole_lateness_from: string;
  monthly_requests: string;
  submit_within_days: string;
  /** PUNCH_LOCATION (T-0242). */
  mode: PunchLocationMode;
  channels: PunchChannel[];
  /** '' = none chosen. */
  location_group_id: string;
  /** Keep the coordinates of a punch not inside a fence (S2; absent on the server = true). */
  keep_outside_position: boolean;
  /** The company's default location policy (new hires and everybody no policy covers). */
  is_default: boolean;
}

/** Errors by the contract's field path (`overtime.limits.daily_minutes`), so the server's answer lands on the same field. */
export type PolicyErrors = Partial<Record<string, string>>;

const EMPTY_LIMITS: ReasonLimitsForm = { monthly_requests: '', monthly_minutes: '', daily_minutes: '', past_days: '' };

/** Minutes → "10" or "10:30". */
export function durationText(minutes: number | null | undefined): string {
  if (minutes === null || minutes === undefined) return '';
  const rest = minutes % 60;
  return rest === 0 ? String(minutes / 60) : `${Math.floor(minutes / 60)}:${String(rest).padStart(2, '0')}`;
}

/** "10" / "10:30" (Arabic-Indic digits too) → minutes; '' → null; anything else → NaN. */
export function minutesOfText(text: string): number | null {
  const typed = toLatinDigits(text).trim();
  if (!typed) return null;
  const match = /^(\d{1,4})(?::([0-5]\d))?$/.exec(typed);
  return match ? Number(match[1]) * 60 + Number(match[2] ?? 0) : Number.NaN;
}

/** A whole number as typed; '' → null; anything else → NaN. */
export function wholeOfText(text: string): number | null {
  const typed = toLatinDigits(text).trim();
  if (!typed) return null;
  return /^\d{1,6}$/.test(typed) ? Number(typed) : Number.NaN;
}

/** "1.75" → 17500; '' → null; anything else → NaN (more than 4 decimals too). */
export function basisPointsOf(text: string): number | null {
  const typed = toLatinDigits(text).trim().replace('٫', '.');
  if (!typed) return null;
  return /^\d{1,2}(\.\d{1,4})?$/.test(typed) ? Math.round(Number(typed) * 10_000) : Number.NaN;
}

/** 17500 → "1.75". */
export const multiplierText = (bp: number): string => String(bp / 10_000);

const reasonForm = (limits: ExcuseReasonLimits | null | undefined): ReasonLimitsForm =>
  limits
    ? {
        monthly_requests: limits.monthly_requests === null ? '' : String(limits.monthly_requests),
        monthly_minutes: durationText(limits.monthly_minutes),
        daily_minutes: durationText(limits.daily_minutes),
        past_days: limits.past_days === null ? '' : String(limits.past_days),
      }
    : { ...EMPTY_LIMITS };

/**
 * The form of a policy, or of a new one of `kind` (the defaults are the behaviour before policies). `today` is the
 * start day offered where the policy has none.
 */
export function formOf(policy: TimePolicy | null, today: string = todayCivilDate()): PolicyForm {
  const overtime = policy?.overtime;
  const excuse = policy?.excuse;
  const correction = policy?.punch_correction;
  const location = policy?.punch_location;
  return {
    name: policy?.name ?? '',
    applies_to_all: policy?.applies_to_all ?? false,
    org_unit_ids: [...(policy?.org_unit_ids ?? [])],
    employee_ids: [...(policy?.employee_ids ?? [])],
    group_ids: [...(policy?.group_ids ?? [])],
    money: overtime?.money.enabled ?? true,
    rate: overtime?.money.rate ?? 'NORMAL',
    custom: overtime?.money.rate === 'CUSTOM' && overtime.money.multiplier_bp !== null ? multiplierText(overtime.money.multiplier_bp) : '',
    time_off: overtime?.time_off_enabled ?? false,
    limits: Boolean(overtime?.limits),
    overtime_limits: {
      daily_minutes: durationText(overtime?.limits?.daily_minutes),
      weekly_minutes: durationText(overtime?.limits?.weekly_minutes),
      monthly_minutes: durationText(overtime?.limits?.monthly_minutes),
    },
    two_punches: overtime?.conditions.two_punches ?? false,
    full_shift: overtime?.conditions.full_shift ?? false,
    kinds: [...(excuse?.kinds ?? EXCUSE_KINDS)],
    reasons: excuse?.reasons ?? 'PERSONAL_AND_WORK',
    personal: reasonForm(excuse?.personal),
    work: reasonForm(excuse?.work),
    whole_lateness: excuse?.whole_lateness_over_grace ?? false,
    whole_lateness_from: excuse?.whole_lateness_from ?? today,
    monthly_requests: correction?.monthly_requests == null ? '' : String(correction.monthly_requests),
    submit_within_days: correction?.submit_within_days == null ? '' : String(correction.submit_within_days),
    // A new location policy is closed until HR opens it (fail closed, like the default); the phone only (O2).
    mode: location?.mode ?? 'BLOCKED',
    channels: [...(location?.channels ?? ['MOBILE'])],
    location_group_id: location?.location_group_id ?? '',
    keep_outside_position: location?.keep_outside_position ?? true,
    is_default: policy?.is_default ?? false,
  };
}

export const allowsPersonal = (reasons: ExcuseReasons) => reasons !== 'WORK_ONLY';
export const allowsWork = (reasons: ExcuseReasons) => reasons !== 'PERSONAL_ONLY';

/** The multiplier the form asks for, in basis points; null/NaN while the custom value is missing or not a number. */
export function chosenBasisPoints(form: Pick<PolicyForm, 'rate' | 'custom'>): number | null {
  return form.rate === 'CUSTOM' ? basisPointsOf(form.custom) : RATE_BP[form.rate];
}

const ERR = 'policies.err';
const LATENESS_FROM = 'excuse.whole_lateness_from';

function checkRange(errors: PolicyErrors, path: string, value: number | null, [min, max]: readonly [number, number]) {
  if (value === null) return;
  if (Number.isNaN(value)) errors[path] = `${ERR}.number`;
  else if (value < min || value > max) errors[path] = `${ERR}.range`;
}

/** What the form itself can tell; every key is a contract path and an i18n key of the `schedule` namespace. */
export function validatePolicy(kind: TimePolicyKind, form: PolicyForm, today: string = todayCivilDate(), savedFrom: string | null = null): PolicyErrors {
  const errors: PolicyErrors = {};
  const name = form.name.trim();
  if (!name) errors.name = `${ERR}.required`;
  else if ([...name].length > NAME_MAX) errors.name = `${ERR}.nameLong`;
  if (!form.applies_to_all && form.org_unit_ids.length === 0 && form.employee_ids.length === 0 && form.group_ids.length === 0) errors.applies_to_all = 'policies.refused.NO_TARGETS';
  if (kind === 'OVERTIME') {
    if (!form.money && !form.time_off) errors.overtime = 'policies.refused.NO_COMPENSATION';
    if (form.money && form.rate === 'CUSTOM') {
      const bp = basisPointsOf(form.custom);
      if (bp === null) errors['overtime.money.multiplier_bp'] = `${ERR}.required`;
      else if (Number.isNaN(bp)) errors['overtime.money.multiplier_bp'] = `${ERR}.multiplier`;
      else if (bp < LEGAL_MINIMUM_BP) errors['overtime.money.multiplier_bp'] = 'policies.refused.BELOW_LEGAL_MINIMUM';
      else if (bp > MAX_MULTIPLIER_BP) errors['overtime.money.multiplier_bp'] = 'policies.refused.TOO_HIGH';
    }
    if (form.limits) {
      const values = OVERTIME_LIMITS.map((limit) => [limit, minutesOfText(form.overtime_limits[limit])] as const);
      for (const [limit, value] of values) {
        if (value !== null && (Number.isNaN(value) || value < 1)) errors[`overtime.limits.${limit}`] = `${ERR}.duration`;
        else if (value !== null && value > RANGES.overtime[limit]) errors[`overtime.limits.${limit}`] = `${ERR}.range`;
      }
      if (values.every(([, value]) => value === null)) errors['overtime.limits'] = 'policies.refused.AT_LEAST_ONE';
    }
  }
  if (kind === 'EXCUSE') {
    if (form.kinds.length === 0) errors['excuse.kinds'] = `${ERR}.kinds`;
    if (form.whole_lateness) {
      const from = form.whole_lateness_from;
      if (!isCivilDate(from)) errors[LATENESS_FROM] = `${ERR}.day`;
      // The day the policy has already is never refused.
      else if (from !== savedFrom && Math.abs(daysFromTo(today, from)) > LATENESS_DAYS_MAX) errors[LATENESS_FROM] = 'policies.refused.LATENESS_DAY';
    }
    for (const reason of ['personal', 'work'] as const) {
      if (reason === 'personal' ? !allowsPersonal(form.reasons) : !allowsWork(form.reasons)) continue;
      for (const limit of REASON_LIMITS) {
        const path = `excuse.${reason}.${limit}`;
        const text = form[reason][limit];
        if (limit === 'monthly_minutes' || limit === 'daily_minutes') {
          const value = minutesOfText(text);
          if (value !== null && Number.isNaN(value)) errors[path] = `${ERR}.duration`;
          else checkRange(errors, path, value, RANGES.reason[limit]);
        } else checkRange(errors, path, wholeOfText(text), RANGES.reason[limit]);
      }
    }
  }
  if (kind === 'PUNCH_LOCATION') {
    if (form.mode !== 'BLOCKED' && form.channels.length === 0) errors['punch_location.channels'] = `${ERR}.channels`;
    if (form.mode === 'LOCATION_GROUP' && !form.location_group_id) errors['punch_location.location_group_id'] = `${ERR}.group`;
  }
  if (kind === 'PUNCH_CORRECTION') {
    checkRange(errors, 'punch_correction.monthly_requests', wholeOfText(form.monthly_requests), RANGES.correction.monthly_requests);
    checkRange(errors, 'punch_correction.submit_within_days', wholeOfText(form.submit_within_days), RANGES.correction.submit_within_days);
  }
  return errors;
}

const reasonLimits = (limits: ReasonLimitsForm): ExcuseReasonLimits => ({
  monthly_requests: wholeOfText(limits.monthly_requests),
  monthly_minutes: minutesOfText(limits.monthly_minutes),
  daily_minutes: minutesOfText(limits.daily_minutes),
  past_days: wholeOfText(limits.past_days),
});

/** A valid form → the body of create / update. Only the rules of `kind` are sent. */
export function toPolicyInput(kind: TimePolicyKind, form: PolicyForm, expectedVersion?: number): TimePolicyInput {
  const input: TimePolicyInput = {
    kind,
    name: form.name.trim(),
    applies_to_all: form.applies_to_all,
    org_unit_ids: form.applies_to_all ? [] : form.org_unit_ids,
    employee_ids: form.applies_to_all ? [] : form.employee_ids,
    group_ids: form.applies_to_all ? [] : form.group_ids,
    ...(expectedVersion === undefined ? {} : { expected_version: expectedVersion }),
  };
  if (kind === 'OVERTIME') {
    input.overtime = {
      money: { enabled: form.money, rate: form.rate, multiplier_bp: form.rate === 'CUSTOM' ? basisPointsOf(form.custom) : null },
      time_off_enabled: form.time_off,
      limits: form.limits
        ? {
            daily_minutes: minutesOfText(form.overtime_limits.daily_minutes),
            weekly_minutes: minutesOfText(form.overtime_limits.weekly_minutes),
            monthly_minutes: minutesOfText(form.overtime_limits.monthly_minutes),
          }
        : null,
      conditions: { two_punches: form.two_punches, full_shift: form.full_shift },
    };
  }
  if (kind === 'EXCUSE') {
    input.excuse = {
      kinds: EXCUSE_KINDS.filter((excuseKind) => form.kinds.includes(excuseKind)),
      reasons: form.reasons,
      personal: allowsPersonal(form.reasons) ? reasonLimits(form.personal) : null,
      work: allowsWork(form.reasons) ? reasonLimits(form.work) : null,
      whole_lateness_over_grace: form.whole_lateness,
      ...(form.whole_lateness ? { whole_lateness_from: form.whole_lateness_from } : {}),
    };
  }
  if (kind === 'PUNCH_CORRECTION') {
    input.punch_correction = {
      monthly_requests: wholeOfText(form.monthly_requests),
      submit_within_days: wholeOfText(form.submit_within_days),
    };
  }
  if (kind === 'PUNCH_LOCATION') {
    input.punch_location = {
      mode: form.mode,
      channels: PUNCH_CHANNELS.filter((channel) => form.channels.includes(channel)),
      location_group_id: form.mode === 'LOCATION_GROUP' ? form.location_group_id : null,
      // Always sent: the rules are replaced whole, and an absent flag would turn keeping back on.
      keep_outside_position: form.keep_outside_position,
    };
    // Absent = unchanged; false is never sent (the default is moved by marking another one).
    if (form.is_default) input.is_default = true;
  }
  return input;
}

/** Codes of the policy calls with a sentence under `policies.refused`. */
export const POLICY_REFUSALS: ReadonlySet<string> = new Set([
  'NO_TARGETS',
  'TARGETS_WITH_ALL',
  'UNKNOWN_ID',
  'TOO_MANY',
  'NO_COMPENSATION',
  'BELOW_LEGAL_MINIMUM',
  'TOO_HIGH',
  'NOT_THE_RATE',
  'AT_LEAST_ONE',
  'REASON_NOT_ALLOWED',
  'NAME_TAKEN',
  'STALE_VERSION',
  'LAST_POLICY',
  'NOT_THE_SAME_SET',
  'KIND_FIXED',
  'NOT_FOR_KIND',
  'NOT_FOR_MODE',
  'DEFAULT_REQUIRED',
  'IS_DEFAULT',
  'IN_USE',
]);

/** A code whose sentence depends on the field (`<field>:<code>` → i18n key of the `schedule` namespace). */
const FIELD_REFUSALS: Readonly<Record<string, string>> = {
  'excuse.whole_lateness_from:INVALID_VALUE': 'policies.refused.LATENESS_DAY',
  'excuse.whole_lateness_from:SHEET_CONFIRMED': 'policies.refused.LATENESS_CONFIRMED',
  'group_ids:UNKNOWN_ID': 'policies.refused.TARGET_GROUP_UNKNOWN',
  'punch_location.location_group_id:UNKNOWN_ID': 'policies.refused.GROUP_UNKNOWN',
  'punch_location.location_group_id:REQUIRED': `${ERR}.group`,
  'punch_location.channels:INVALID_VALUE': `${ERR}.channels`,
  'punch_location:REQUIRED': 'policies.refused.RULES_REQUIRED',
};

/**
 * A refusal → errors on the fields the form has (same paths), and sentences that belong to no field
 * (`expected_version`, `kind`, `id`, `policy_ids`, or a field the form does not show).
 */
export function readPolicyRefusal(
  details: ReadonlyArray<{ field: string; code: string }>,
  shown: ReadonlySet<string>,
): { errors: PolicyErrors; general: string[] } {
  const errors: PolicyErrors = {};
  const general: string[] = [];
  for (const { field, code } of details) {
    const special = FIELD_REFUSALS[`${field}:${code}`];
    const key =
      special ?? (POLICY_REFUSALS.has(code) ? `policies.refused.${code}` : code === 'INVALID_LENGTH' ? `${ERR}.nameLong` : `${ERR}.range`);
    if (shown.has(field)) errors[field] = key;
    else if (special || POLICY_REFUSALS.has(code)) general.push(key);
  }
  return { errors, general };
}

/** Every path the form of `kind` shows (a refusal on another path is said above the fields). */
export function shownPaths(kind: TimePolicyKind, form: PolicyForm): ReadonlySet<string> {
  const paths = ['name', 'applies_to_all', 'org_unit_ids', 'employee_ids', 'group_ids'];
  if (kind === 'OVERTIME') {
    paths.push('overtime', 'overtime.money.multiplier_bp', 'overtime.limits', ...OVERTIME_LIMITS.map((limit) => `overtime.limits.${limit}`));
  }
  if (kind === 'EXCUSE') {
    paths.push('excuse.kinds', 'excuse.personal', 'excuse.work');
    if (form.whole_lateness) paths.push(LATENESS_FROM);
    for (const reason of ['personal', 'work'] as const) {
      if (reason === 'personal' ? allowsPersonal(form.reasons) : allowsWork(form.reasons)) paths.push(...REASON_LIMITS.map((limit) => `excuse.${reason}.${limit}`));
    }
  }
  if (kind === 'PUNCH_CORRECTION') paths.push('punch_correction.monthly_requests', 'punch_correction.submit_within_days');
  if (kind === 'PUNCH_LOCATION') paths.push('punch_location.channels', 'punch_location.location_group_id', 'is_default');
  return new Set(paths);
}

export interface LatenessNote {
  key: 'latenessFromMissing' | 'latenessFromPast' | 'latenessFromMoved' | 'latenessPeople' | 'latenessOff';
  /** The day the sentence names. */
  date?: string;
}

/**
 * What saving does to days already counted, by the rule of the server (attendance `ExcuseRules::dated`): a start day in
 * the past counts the days since it again, moving it changes the past days between the two, and switching off keeps what
 * was counted until yesterday.
 */
export function latenessNotes(saved: ExcuseRules | null | undefined, form: Pick<PolicyForm, 'whole_lateness' | 'whole_lateness_from'>, today: string): LatenessNote[] {
  const on = saved?.whole_lateness_over_grace ?? false;
  const was = on ? (saved?.whole_lateness_from ?? null) : null;
  if (!form.whole_lateness) return was && was < today ? [{ key: 'latenessOff', date: was }] : [];
  const from = form.whole_lateness_from;
  const notes: LatenessNote[] = on && !was ? [{ key: 'latenessFromMissing' }] : [];
  if (isCivilDate(from)) {
    if (!was && from < today) notes.push({ key: 'latenessFromPast', date: from });
    if (was && was !== from && (was < today || from < today)) notes.push({ key: 'latenessFromMoved', date: was });
  }
  return [...notes, { key: 'latenessPeople' }];
}

/** True when the policy counts the whole lateness on some day, now or in an earlier time: a delete changes those days. */
export const countsWholeLateness = (rules: ExcuseRules | null | undefined): boolean =>
  Boolean(rules && ((rules.whole_lateness_over_grace && rules.whole_lateness_from) || (rules.whole_lateness_before ?? []).length > 0));

/** The ids of a kind after moving one by `step` (−1 = up, +1 = down); null when it cannot move. */
export function movedIds(ids: readonly string[], id: string, step: -1 | 1): string[] | null {
  const from = ids.indexOf(id);
  const to = from + step;
  if (from === -1 || to < 0 || to >= ids.length) return null;
  return placedIds(ids, id, to);
}

/** The ids after putting `id` at `index` (drag and drop). */
export function placedIds(ids: readonly string[], id: string, index: number): string[] {
  const rest = ids.filter((other) => other !== id);
  const at = Math.max(0, Math.min(index, rest.length));
  return [...rest.slice(0, at), id, ...rest.slice(at)];
}

/** The tightest limit an overtime policy sets, for the list (minutes, with its period); null = none. */
export function limitsOf(rules: OvertimeRules | null | undefined): Array<{ period: OvertimeLimit; minutes: number }> {
  if (!rules?.limits) return [];
  return OVERTIME_LIMITS.flatMap((period) => {
    const minutes = rules.limits?.[period];
    return minutes === null || minutes === undefined ? [] : [{ period, minutes }];
  });
}

// --- who more than one policy names (slice 2) ------------------------------------------------------

/** The id the server gives a policy that is not saved yet in a conflict preview. */
export const UNSAVED_POLICY_ID = '00000000-0000-0000-0000-000000000000';

/** Employees who share the same winner and the same policies that lose: one line of the report. */
export interface ConflictLine {
  winnerId: string;
  /** The policies that name them and do not apply, in position order. */
  otherIds: string[];
  employeeIds: string[];
}

/** The report's lines: the listed employees by the pair (winner, the ones that lose), largest group first. */
export function conflictLines(items: readonly TimePolicyConflict[]): ConflictLine[] {
  const lines = new Map<string, ConflictLine>();
  for (const { employee_id, winner_policy_id, other_policy_ids } of items) {
    const key = [winner_policy_id, ...other_policy_ids].join('|');
    const line = lines.get(key) ?? { winnerId: winner_policy_id, otherIds: [...other_policy_ids], employeeIds: [] };
    line.employeeIds.push(employee_id);
    lines.set(key, line);
  }
  return [...lines.values()].sort((a, b) => b.employeeIds.length - a.employeeIds.length);
}

/** True when the report has something to say before a save: somebody is named twice, or the server may not count. */
export const hasConflictNews = (conflicts: TimePolicyConflicts | null | undefined): boolean =>
  Boolean(conflicts && (conflicts.hidden || conflicts.count > 0));

// --- overtime request (item 4) -------------------------------------------------------------------

/** Where each refusal of the employee's policy belongs in the overtime request form (same fields as the server). */
export const POLICY_PROBLEM_FIELD: Readonly<Record<OvertimePolicyProblem, 'work_date' | 'hours' | 'general'>> = {
  NO_POLICY: 'general',
  DAY_NOT_OVER: 'work_date',
  TWO_PUNCHES_MISSING: 'work_date',
  SHIFT_NOT_COMPLETE: 'work_date',
  OVER_DAILY_LIMIT: 'hours',
  OVER_WEEKLY_LIMIT: 'hours',
  OVER_MONTHLY_LIMIT: 'hours',
};

export const OVERTIME_POLICY_PROBLEMS = Object.keys(POLICY_PROBLEM_FIELD) as OvertimePolicyProblem[];

// --- punch correction (item 5) -------------------------------------------------------------------

/** Days between two civil dates (b − a). */
function daysBetween(a: string, b: string): number {
  return Math.round((Date.parse(`${b}T00:00:00Z`) - Date.parse(`${a}T00:00:00Z`)) / 86_400_000);
}

/** True when the policy's window has passed for `workDate` (the server refuses OUTSIDE_WINDOW). */
export function outsideWindow(rules: PunchCorrectionRules | null | undefined, workDate: string, today: string): boolean {
  if (!rules || rules.submit_within_days === null || !/^\d{4}-\d{2}-\d{2}$/.test(workDate)) return false;
  return daysBetween(workDate, today) > rules.submit_within_days;
}
