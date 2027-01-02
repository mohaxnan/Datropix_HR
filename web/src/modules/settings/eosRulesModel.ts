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
  days_per_year: string;
  first_years: string;
  first_rate_bp: string;
  after_rate_bp: string;
  leave_days_per_month: string;
  tiers: Array<{ years: string; exceeding: boolean; share: string }>;
  awards: Record<string, AwardPolicy>;
}
/** `tier.<n>` = the years of a line of the resignation tiers. */
export type RuleErrors = Record<string, string>;

export const SHARES = ['0/1', '1/3', '1/2', '2/3', '1/1'];
const shareOf = ({ numerator, denominator }: Tier) => (numerator === 0 ? '0/1' : numerator === denominator ? '1/1' : `${numerator}/${denominator}`);

/** The version that holds on `day`: the latest that starts on it or before, else the first of all, as the server reads it. */
export function versionOn(versions: readonly EosRulesVersion[], day: string): EosRulesVersion | undefined {
  const sorted = [...versions].sort((a, b) => a.effective_from.localeCompare(b.effective_from));
  return sorted.filter((one) => one.effective_from <= day).at(-1) ?? sorted[0];
}
export const nextAfter = (versions: readonly EosRulesVersion[], day: string): string | null =>
  versions.map((one) => one.effective_from).filter((from) => from > day).sort()[0] ?? null;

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
  const firstLow = rules.first_years > 0 && rules.first_rate_bp < LAW.first_rate_bp;
  if (rules.days_per_year > LAW.days_per_year) below.push('days_per_year');
  // The first years may be more than five only when they pay as much as the law has given by then.
  if (rules.first_years > LAW.first_years && !firstLow && rules.first_years * rules.first_rate_bp < LAW.first_years * LAW.first_rate_bp + (rules.first_years - LAW.first_years) * LAW.after_rate_bp) below.push('first_years');
  if (firstLow) below.push('first_rate_bp');
  if (rules.after_rate_bp < LAW.after_rate_bp) below.push('after_rate_bp');
  for (const key of ['wage_components', 'leave_wage_components'] as const) if (!WAGE.every((part) => rules[key].includes(part))) below.push(key);
  if (rules.leave_days_per_month > LAW.leave_days_per_month) below.push('leave_days_per_month');
  const year = rules.days_per_year;
  const turns = [...rules.resignation_tiers, ...LAW.resignation_tiers].flatMap(({ min_years }) => [min_years * year, min_years * year + 1]);
  if (turns.some((days) => partAfter(rules.resignation_tiers, year, days) < partAfter(LAW.resignation_tiers, year, days) - 1e-9)) below.push('resignation_tiers');
  for (const [type, policy] of Object.entries(rules.awards)) if (LAW.awards[type] && !policiesOf(type).includes(policy)) below.push(`awards.${type}`);
  return below;
}

/** The typed version, or what is wrong with it (keys under `hub.eos.add.error`). */
export function readRules(values: RuleValues): { input: EosRulesInput | null; errors: RuleErrors } {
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
  if (Object.keys(errors).every((key) => key === 'effective_from')) for (const key of belowLaw(rules)) errors[key] = 'belowLaw';
  return { input: Object.keys(errors).length > 0 ? null : { effective_from: values.effective_from, rules }, errors };
}

const canonical = (rules: EosRules) =>
  JSON.stringify([
    rules.days_per_year, rules.first_years, rules.first_rate_bp, rules.after_rate_bp, rules.leave_days_per_month, [...rules.wage_components].sort(), [...rules.leave_wage_components].sort(),
    rules.resignation_tiers.map((tier) => [tier.min_years, tier.numerator, tier.denominator, !!tier.exceeding]), Object.entries(rules.awards).sort(([a], [b]) => a.localeCompare(b)),
  ]);
/** The version that was sent is in the list: same day, same values. */
export const isSaved = (versions: readonly EosRulesVersion[], sent: EosRulesInput) => versions.some((one) => one.effective_from === sent.effective_from && canonical(one.rules) === canonical(sent.rules));

/** The server's refusals at their fields. What has no field here is left to the general message. */
export function refusedRules(details: ReadonlyArray<{ field: string; code: string }>): RuleErrors {
  const errors: RuleErrors = {};
  for (const { field, code } of details) {
    const key = field.replace(/^rules\./, '');
    errors[key] ??= code === 'DUPLICATE' ? 'duplicate' : code === 'BELOW_LEGAL_MINIMUM' ? 'belowLaw' : 'refused';
  }
  return errors;
}
