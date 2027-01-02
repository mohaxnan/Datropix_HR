import type { Schemas } from '@datropix/api-client';
import { readUnits } from '@/lib/numbers';

// A version of the end-of-service rules (T-0290). The limits are those of the server (`eos/src/rules.rs`: `problems` and
// `below_legal_minimum`); what is checked here only says it before sending.

export type EosRules = Schemas['EosRules'];
export type EosRulesVersion = Schemas['EosRulesVersion'];
export type EosRulesInput = Schemas['EosRulesInput'];
export type AwardPolicy = Schemas['AwardPolicy'];
type Tier = Schemas['ResignationTier'];

const WAGE = ['BASIC', 'HOUSING', 'OTHER'] as const satisfies EosRules['wage_components'];
/** The least the Labour Law allows (Articles 84, 85, 111). */
export const LAW: EosRules = {
  days_per_year: 365,
  first_years: 5,
  first_rate_bp: 5000,
  after_rate_bp: 10_000,
  wage_components: [...WAGE],
  leave_wage_components: [...WAGE],
  leave_days_per_month: 30,
  resignation_tiers: [
    { min_years: 0, numerator: 0, denominator: 1, exceeding: false },
    { min_years: 2, numerator: 1, denominator: 3, exceeding: false },
    { min_years: 5, numerator: 2, denominator: 3, exceeding: true },
    { min_years: 10, numerator: 1, denominator: 1, exceeding: false },
  ],
  awards: {
    CONTRACT_END: 'FULL',
    EMPLOYER_TERMINATION: 'FULL',
    ART_77_UNLAWFUL: 'FULL',
    ART_80_DISMISSAL: 'NONE',
    ART_81_EMPLOYEE_EXIT: 'FULL',
    PROBATION: 'NONE',
    RESIGNATION: 'RESIGNATION_TIERS',
    RESIGNATION_ART_87: 'FULL',
    MUTUAL_AGREEMENT: 'FULL',
    CLOSURE: 'FULL',
    RETIREMENT: 'FULL',
    DEATH: 'FULL',
    FORCE_MAJEURE: 'FULL',
  },
};
const POLICIES = ['NONE', 'RESIGNATION_TIERS', 'FULL'] as const satisfies readonly AwardPolicy[];
/** What a reason of leaving may be given: the law's award or more. One choice only = nothing to choose. */
export const policiesOf = (type: string): AwardPolicy[] => POLICIES.slice(POLICIES.indexOf(LAW.awards[type] ?? 'FULL'));

/** What the form holds; numbers as typed. */
export interface RuleValues {
  effective_from: string;
  /** Why a version is corrected; counts only for a correction. */
  reason: string;
  days_per_year: string;
  first_years: string;
  first_rate_bp: string;
  after_rate_bp: string;
  leave_days_per_month: string;
  tiers: Array<{ years: string; exceeding: boolean; share: string }>;
  awards: Record<string, AwardPolicy>;
}
export const NUMBER_FIELDS = ['first_years', 'first_rate_bp', 'after_rate_bp', 'days_per_year', 'leave_days_per_month'] as const;
export type NumberField = (typeof NUMBER_FIELDS)[number];
/** `tier.<n>` = the years of a line of the resignation tiers. */
export type RuleErrors = Record<string, string>;

export const SHARES = ['0/1', '1/3', '1/2', '2/3', '1/1'];
const shareOf = ({ numerator, denominator }: Tier) => (numerator === 0 ? '0/1' : numerator === denominator ? '1/1' : `${numerator}/${denominator}`);

/** What a correction replaced is only read: of each day one version counts, and only that one can be corrected. */
export const standing = (versions: readonly EosRulesVersion[]) => versions.filter((one) => !one.replaced_by_id);
/** What `version` replaced, the newest first. */
export function replacedBy(versions: readonly EosRulesVersion[], version: EosRulesVersion): EosRulesVersion[] {
  const before = versions.find((one) => one.id === version.replaces_id);
  return before ? [before, ...replacedBy(versions.filter((one) => one.id !== version.id), before)] : [];
}
/** The settlements calculated with a version or with what it replaced: a correction does the same to all of them. */
export function usedOn(versions: readonly EosRulesVersion[], version: EosRulesVersion): Schemas['EosRulesUse'] {
  const sum = { drafts: 0, sent: 0, confirmed: 0, paid: 0 };
  for (const { used_by } of [version, ...replacedBy(versions, version)]) for (const key of USES) sum[key] += used_by?.[key] ?? 0;
  return sum;
}
export const USES = ['drafts', 'sent', 'confirmed', 'paid'] as const;

/** The version that holds on `day`: the latest that starts on it or before, else the first of all, as the server reads it. */
export function versionOn(versions: readonly EosRulesVersion[], day: string): EosRulesVersion | undefined {
  const sorted = standing(versions).sort((a, b) => a.effective_from.localeCompare(b.effective_from));
  return sorted.filter((one) => one.effective_from <= day).at(-1) ?? sorted[0];
}
export const nextAfter = (versions: readonly EosRulesVersion[], day: string): string | null =>
  versions.map((one) => one.effective_from).filter((from) => from > day).sort()[0] ?? null;

/** What the form holds, which of it was typed (by the path of the value), and what stands at the minimum instead. */
export interface RuleForm {
  values: RuleValues;
  typed: readonly string[];
  raised: string[];
}
/**
 * The form on the base of `version`: every value is that version's except the ones that were typed. So another day, or a
 * version that appeared meanwhile, never leaves a value of an earlier base behind.
 */
export function rebased(version: EosRulesVersion | undefined, day: string, before?: RuleForm): RuleForm {
  const { values, raised } = startFrom(version, day);
  if (!before) return { values, typed: [], raised };
  const next: RuleValues = { ...values, reason: before.values.reason, awards: { ...values.awards } };
  for (const field of before.typed) {
    const type = field.split('.')[1];
    if (type) next.awards[type] = before.values.awards[type]!;
    else if (field === 'resignation_tiers') next.tiers = before.values.tiers;
    else next[field as NumberField] = before.values[field as NumberField];
  }
  return { values: next, typed: before.typed, raised: raised.filter((field) => !before.typed.includes(field)) };
}

/** The form as a version stands. What of it is below the legal minimum starts at the minimum instead; `raised` names it. */
export function startFrom(version: EosRulesVersion | undefined, effective_from: string): { values: RuleValues; raised: string[] } {
  const own = version?.rules ?? LAW;
  const raised = belowLaw({ ...own, awards: { ...LAW.awards, ...own.awards } });
  const pick = <K extends keyof EosRules>(key: K): EosRules[K] => (raised.includes(key) ? LAW[key] : own[key]);
  const tiers = pick('resignation_tiers');
  return {
    raised,
    values: {
      effective_from,
      reason: '',
      days_per_year: String(pick('days_per_year')),
      first_years: String(pick('first_years')),
      first_rate_bp: String(pick('first_rate_bp') / 100),
      after_rate_bp: String(pick('after_rate_bp') / 100),
      leave_days_per_month: String(pick('leave_days_per_month')),
      tiers: (tiers[0]?.min_years === 0 ? tiers : [LAW.resignation_tiers[0]!, ...tiers]).map((tier) => ({ years: String(tier.min_years), exceeding: !!tier.exceeding, share: shareOf(tier) })),
      awards: Object.fromEntries(Object.keys(LAW.awards).map((type) => [type, raised.includes(`awards.${type}`) ? LAW.awards[type]! : (own.awards[type] ?? LAW.awards[type]!)])),
    },
  };
}

function partAfter(tiers: readonly Tier[], year: number, days: number): number {
  const tier = tiers.filter(({ min_years, exceeding }) => (exceeding ? days > min_years * year : days >= min_years * year)).at(-1);
  return tier ? tier.numerator / tier.denominator : 0;
}

/** The values that give less than the Labour Law, by their path, as the server names them. */
export function belowLaw(rules: EosRules): string[] {
  const below: string[] = [];
  // Every rate is for a year of its own length: a shorter year than the law's counts in the employee's favour.
  const own = rules.days_per_year;
  const year = Math.max(LAW.days_per_year, own);
  const firstLow = rules.first_years > 0 && rules.first_rate_bp * year < LAW.first_rate_bp * own;
  const bend = rules.first_years * own;
  const lawBend = LAW.first_years * year;
  const due = LAW.first_years * LAW.first_rate_bp * year + (bend - lawBend) * LAW.after_rate_bp;
  // A first rate that is too low is judged as if it were just enough, so that both values are named at once.
  const enough = Math.ceil((LAW.first_rate_bp * own) / year);
  if (rules.days_per_year > LAW.days_per_year) below.push('days_per_year');
  // The first years may be more than five only when they pay as much as the law has given by then.
  if (bend > lawBend && rules.first_years * Math.max(rules.first_rate_bp, enough) * year < due) below.push('first_years');
  if (firstLow) below.push('first_rate_bp');
  if (rules.after_rate_bp * year < LAW.after_rate_bp * own) below.push('after_rate_bp');
  for (const key of ['wage_components', 'leave_wage_components'] as const) if (!WAGE.every((part) => rules[key].includes(part))) below.push(key);
  if (rules.leave_days_per_month > LAW.leave_days_per_month) below.push('leave_days_per_month');
  const turns = [...rules.resignation_tiers.map((tier) => tier.min_years * own), ...LAW.resignation_tiers.map((tier) => tier.min_years * year)].flatMap((days) => [days, days + 1]);
  if (turns.some((days) => partAfter(rules.resignation_tiers, own, days) < partAfter(LAW.resignation_tiers, year, days) - 1e-9)) below.push('resignation_tiers');
  for (const [type, policy] of Object.entries(rules.awards)) if (LAW.awards[type] && !policiesOf(type).includes(policy)) below.push(`awards.${type}`);
  return below;
}

/** The values that give more than the Labour Law, as the server names them (`above_legal_minimum`); the mock answers with it. */
export function aboveLaw(rules: EosRules): string[] {
  const own = rules.days_per_year;
  const turns = [...rules.resignation_tiers, ...LAW.resignation_tiers].flatMap(({ min_years }) => [min_years * own, min_years * own + 1]);
  return [
    ...(own < LAW.days_per_year ? ['days_per_year'] : []),
    ...(rules.first_years < LAW.first_years ? ['first_years'] : []),
    ...(rules.first_years > 0 && rules.first_rate_bp > LAW.first_rate_bp ? ['first_rate_bp'] : []),
    ...(rules.after_rate_bp > LAW.after_rate_bp ? ['after_rate_bp'] : []),
    ...(rules.leave_days_per_month < LAW.leave_days_per_month ? ['leave_days_per_month'] : []),
    ...(turns.some((days) => partAfter(rules.resignation_tiers, own, days) > partAfter(LAW.resignation_tiers, own, days) + 1e-9) ? ['resignation_tiers'] : []),
    ...Object.entries(rules.awards).filter(([type, policy]) => LAW.awards[type] && policiesOf(type).indexOf(policy) > 0).map(([type]) => `awards.${type}`),
  ];
}

/** The typed version, or the correction of `corrected`, or what is wrong with it (keys under `hub.eos.add.error`). */
export function readRules(values: RuleValues, corrected?: EosRulesVersion): { input: EosRulesInput | null; rules: EosRules; errors: RuleErrors } {
  const errors: RuleErrors = {};
  const whole = (key: string, text: string, min: number, max: number, code: string) => {
    const value = readUnits(text, { decimals: 0, digits: 3 });
    if (value === null || value < min || value > max) errors[key] = text.trim() ? code : 'required';
    return value ?? 0;
  };
  const percent = (key: 'first_rate_bp' | 'after_rate_bp') => {
    const value = readUnits(values[key], { decimals: 2, digits: 3 });
    if (value === null || value < 0 || value > 20_000) errors[key] = values[key].trim() ? 'percent' : 'required';
    return value ?? 0;
  };
  if (!/^\d{4}-\d{2}-\d{2}$/.test(values.effective_from)) errors.effective_from = 'required';
  const reason = values.reason.trim();
  const length = [...reason].length;
  if (corrected && (length < 10 || length > 500)) errors.correction_reason = reason ? 'reason' : 'required';
  const rules: EosRules = {
    days_per_year: whole('days_per_year', values.days_per_year, 360, 366, 'days'),
    first_years: whole('first_years', values.first_years, 0, 50, 'years'),
    first_rate_bp: percent('first_rate_bp'),
    after_rate_bp: percent('after_rate_bp'),
    // Every part of the wage counts by law: nothing to choose.
    wage_components: [...WAGE],
    leave_wage_components: [...WAGE],
    leave_days_per_month: whole('leave_days_per_month', values.leave_days_per_month, 28, 31, 'divisor'),
    resignation_tiers: values.tiers.map(({ years, exceeding, share }, index) => {
      const [numerator = 0, denominator = 1] = share.split('/').map(Number);
      return { min_years: index === 0 ? 0 : whole(`tier.${index}`, years, 1, 50, 'tierYears'), numerator, denominator, exceeding: index > 0 && exceeding };
    }),
    awards: values.awards,
  };
  rules.resignation_tiers.forEach((tier, index) => {
    if (index > 0 && !errors[`tier.${index}`] && tier.min_years <= rules.resignation_tiers[index - 1]!.min_years) errors[`tier.${index}`] = 'tierOrder';
  });
  if (Object.keys(errors).every((key) => key === 'effective_from' || key === 'correction_reason')) for (const key of belowLaw(rules)) errors[key] = 'belowLaw';
  return { input: Object.keys(errors).length > 0 ? null : { effective_from: values.effective_from, rules, ...(corrected ? { replaces_id: corrected.id, correction_reason: reason } : {}) }, rules, errors };
}

/** What is typed there cannot be read yet: nothing is said of the value, for the tiers as long as one of them cannot be. */
const isUnread = (errors: RuleErrors, field: string) => Object.entries(errors).some(([key, code]) => code !== 'belowLaw' && (key === field || (field === 'resignation_tiers' && key.startsWith('tier.'))));

/**
 * What of `version` gives more than the law and is taken back by these values (`above_law`): a number that now gives less, and
 * for the resignation tiers and the awards any other value, as the server asks it to be said.
 */
export function takenBack(version: EosRulesVersion, values: RuleValues): string[] {
  const { rules, errors } = readRules(values);
  const old = version.rules;
  return (version.above_law ?? []).filter((field) => {
    if (isUnread(errors, field)) return false;
    if (field === 'first_rate_bp' || field === 'after_rate_bp') return rules[field] < old[field];
    if (field === 'days_per_year' || field === 'first_years' || field === 'leave_days_per_month') return rules[field] > old[field];
    if (field === 'resignation_tiers') return !sameRules({ ...old, resignation_tiers: rules.resignation_tiers }, old);
    const type = field.replace(/^awards\./, '');
    return rules.awards[type] !== old.awards[type];
  });
}

/** The values that are not those of `version`, by their path; one that cannot be read yet is left out. */
export function differing(version: EosRulesVersion, values: RuleValues): { rules: EosRules; fields: string[] } {
  const { rules, errors } = readRules(values);
  const old = version.rules;
  const other = (field: string, patch: Partial<EosRules>) => !isUnread(errors, field) && !sameRules({ ...old, ...patch }, old);
  return {
    rules,
    fields: [
      ...NUMBER_FIELDS.filter((field) => other(field, { [field]: rules[field] })),
      ...(['wage_components', 'leave_wage_components'] as const).filter((field) => other(field, { [field]: rules[field] })),
      ...(other('resignation_tiers', { resignation_tiers: rules.resignation_tiers }) ? ['resignation_tiers'] : []),
      ...Object.keys(rules.awards).filter((type) => (old.awards[type] ?? LAW.awards[type]) !== rules.awards[type]).map((type) => `awards.${type}`),
    ],
  };
}

const canonical = (rules: EosRules) =>
  JSON.stringify([
    rules.days_per_year, rules.first_years, rules.first_rate_bp, rules.after_rate_bp, rules.leave_days_per_month, [...rules.wage_components].sort(), [...rules.leave_wage_components].sort(),
    rules.resignation_tiers.map((tier) => [tier.min_years, tier.numerator, tier.denominator, !!tier.exceeding]), Object.entries(rules.awards).sort(([a], [b]) => a.localeCompare(b)),
  ]);
export const sameRules = (a: EosRules, b: EosRules) => canonical(a) === canonical(b);
/** What was sent is in the list: same day, same values, and for a correction the same version replaced for the same reason. */
export const isSaved = (versions: readonly EosRulesVersion[], sent: EosRulesInput) =>
  versions.some(
    (one) =>
      one.effective_from === sent.effective_from && (one.replaces_id ?? null) === (sent.replaces_id ?? null) && (one.correction_reason ?? null) === (sent.correction_reason ?? null) && sameRules(one.rules, sent.rules),
  );

/** The server's refusals at their fields. What has no field here is left to the general message. */
export function refusedRules(details: ReadonlyArray<{ field: string; code: string }>): RuleErrors {
  const errors: RuleErrors = {};
  for (const { field, code } of details) {
    // Somebody was faster: said as a whole, not at a field.
    if (field === 'replaces_id') continue;
    const key = field.replace(/^rules\./, '');
    errors[key] ??= code === 'DUPLICATE' ? 'duplicate' : code === 'BELOW_LEGAL_MINIMUM' ? 'belowLaw' : 'refused';
  }
  return errors;
}
