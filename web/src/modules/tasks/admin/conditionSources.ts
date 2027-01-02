import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { type ConditionRow, conditionModel } from '@/modules/approvals/approvalsForms';
import type { FormField, RequestType } from '@/modules/approvals/approvalsTypes';
import { usePick } from '@/modules/approvals/approvalsUi';
import { FACT_CODES } from '@/modules/approvals/requestFacts';
import { CONDITION_TYPES, formatUnits } from '@/modules/approvals/designer/formModel';
import { useApprovalsTranslation } from '@/modules/approvals/useApprovalsTranslation';
import { leaveApi } from '@/modules/leave/leaveApi';
import { leaveTypeChoices } from '@/modules/leave/leaveModel';
import { useLeaveTranslation } from '@/modules/leave/useLeaveTranslation';
import { useTasksTranslation } from '../useTasksTranslation';
import { REQUEST_APPROVED, type TaskRuleLine } from './ruleModel';

/** Something a step's condition may ask about, under the name a person knows it by. */
export interface Source {
  /** As the server reads it: `request.days`, `result.f1`. */
  path: string;
  field: FormField;
}

type Fact = { key: string; label: string; type: 'NUMBER' | 'AMOUNT' | 'YES_NO' } | { key: string; label: string; type: 'SINGLE_CHOICE'; codes: keyof typeof FACT_CODES };

/** What the product's own request types carry and a condition can compare (the `facts` of each service). */
const FACTS: Readonly<Record<string, readonly Fact[]>> = {
  leave: [{ key: 'days', label: 'days', type: 'NUMBER' }],
  leave_change: [
    { key: 'kind', label: 'leave_change_kind', type: 'SINGLE_CHOICE', codes: 'leaveChange' },
    { key: 'pay_may_differ', label: 'leave_pay_may_differ', type: 'YES_NO' },
  ],
  loan: [
    { key: 'principal', label: 'principal', type: 'AMOUNT' },
    { key: 'installment_count', label: 'installment_count', type: 'NUMBER' },
    { key: 'kind', label: 'loan_kind', type: 'SINGLE_CHOICE', codes: 'loanKind' },
  ],
  loan_change: [{ key: 'kind', label: 'loan_change_kind', type: 'SINGLE_CHOICE', codes: 'loanChange' }],
  custody_request: [
    { key: 'category', label: 'custody_category', type: 'SINGLE_CHOICE', codes: 'custodyCategory' },
  ],
  letter: [
    { key: 'letter_type', label: 'letter_type', type: 'SINGLE_CHOICE', codes: 'letterType' },
    { key: 'language', label: 'language', type: 'SINGLE_CHOICE', codes: 'letterLanguage' },
  ],
  short_absence: [
    { key: 'minutes', label: 'absence_minutes_number', type: 'NUMBER' },
    { key: 'month_minutes', label: 'absence_month_number', type: 'NUMBER' },
  ],
  business_trip: [{ key: 'days', label: 'days', type: 'NUMBER' }],
  flight_ticket: [{ key: 'ticket_count', label: 'ticket_count', type: 'NUMBER' }],
  overtime_request: [{ key: 'minutes', label: 'overtime_minutes_number', type: 'NUMBER' }],
  discipline_penalty: [
    { key: 'penalty_kind', label: 'penalty_kind', type: 'SINGLE_CHOICE', codes: 'penaltyKind' },
    { key: 'deduction_amount', label: 'deduction_amount', type: 'AMOUNT' },
  ],
  eos_settlement: [
    { key: 'termination_type', label: 'termination_type', type: 'SINGLE_CHOICE', codes: 'terminationType' },
    { key: 'service_days', label: 'service_days', type: 'NUMBER' },
    { key: 'net_amount', label: 'net_amount', type: 'AMOUNT' },
  ],
  payroll_run: [
    { key: 'net_total', label: 'net_total', type: 'AMOUNT' },
    { key: 'employee_count', label: 'employee_count', type: 'NUMBER' },
  ],
};

/** Whose data a rule's conditions can ask about. Several request types have no data in common. */
export interface SourceScope {
  builtIn: string | null;
  typeId: string | null;
}

export function scopeOf(eventCode: string, typeCodes: readonly string[], types: readonly RequestType[] | null | undefined): SourceScope {
  if (eventCode === 'LEAVE_APPROVED') return { builtIn: 'leave', typeId: null };
  if (eventCode !== REQUEST_APPROVED || typeCodes.length !== 1) return { builtIn: null, typeId: null };
  const code = typeCodes[0]!;
  const type = (types ?? []).find((item) => item.code === code);
  const builtIn = code in FACTS ? code : type?.module === 'leave' ? 'leave' : type?.module === 'letters' ? 'letter' : null;
  return { builtIn, typeId: type?.id ?? null };
}

export interface RequestSources {
  sources: readonly Source[];
  loading: boolean;
  failed: boolean;
}

/** The data of a request a condition may ask about: the module's own, then the fields of the type's form. */
export function useRequestSources(scope: SourceScope, wanted: { form: boolean; leaveTypes: boolean }): RequestSources {
  const { t } = useApprovalsTranslation();
  const leaveWords = useLeaveTranslation();
  const client = useApiClient();
  const typeId = wanted.form ? scope.typeId : null;
  const leave = wanted.leaveTypes && scope.builtIn === 'leave';
  const form = useApiLoad(
    async () => {
      if (!typeId) return { data: null, response: new Response() };
      // A type that was never published has only its draft.
      const published = await callApi(() => approvalsApi.getForm(client, typeId, 'published'));
      return published.ok ? { data: published.data, response: new Response() } : approvalsApi.getForm(client, typeId, 'draft');
    },
    [client, typeId],
  );
  const types = useApiLoad(async () => (leave ? leaveApi.listTypes(client) : { data: null, response: new Response() }), [client, leave]);

  const words = (key: string) => ({ label_ar: t(key, { lng: 'ar' }), label_en: t(key, { lng: 'en' }) });
  const sources: Source[] = (FACTS[scope.builtIn ?? ''] ?? []).map((fact) => ({
    path: `request.${fact.key}`,
    field: {
      key: fact.key,
      field_type: fact.type,
      ...words(`fact.label.${fact.label}`),
      required: false,
      ...(fact.type === 'SINGLE_CHOICE' ? { options: FACT_CODES[fact.codes].map((code) => ({ code, ...words(`fact.value.${fact.codes}.${code}`) })) } : {}),
    },
  }));
  if (types.state.status === 'ready' && types.state.data) {
    sources.push({
      path: 'request.leave_type_code',
      field: {
        key: 'leave_type_code',
        field_type: 'SINGLE_CHOICE',
        ...words('fact.label.leave_type_code'),
        required: false,
        // T-0247: the facts carry `private` for every private type, so they are one choice.
        options: leaveTypeChoices(types.state.data.items, {
          ar: leaveWords.t('common.privateType', { lng: 'ar' }),
          en: leaveWords.t('common.privateType', { lng: 'en' }),
        }),
      },
    });
  }
  if (form.state.status === 'ready' && form.state.data) sources.push(...askable(form.state.data.fields, 'request'));
  return {
    sources,
    loading: form.state.status === 'loading' || types.state.status === 'loading',
    // A built-in type without a form of its own answers 404: nothing is missing then.
    failed: (form.state.status === 'failed' && form.state.failure.code !== 'NOT_FOUND') || types.state.status === 'failed',
  };
}

/** The fields a condition can compare: not a text, not several choices. */
export function askable(fields: readonly FormField[], root: 'request' | 'result'): Source[] {
  return fields.filter((field) => field.key && CONDITION_TYPES.has(field.field_type)).map((field) => ({ path: `${root}.${field.key}`, field }));
}

/** Which lists the conditions of `lines` need to be put into words. */
export function wantedBy(lines: readonly TaskRuleLine[]): { form: boolean; leaveTypes: boolean } {
  const text = JSON.stringify(lines.map((line) => line.condition ?? null));
  return { form: /"request\.f\d+"/.test(text), leaveTypes: text.includes('"request.leave_type_code"') };
}

/** A condition in words: "Number of days": 10 or more. Never a key or a code. */
export function useConditionText() {
  const { t } = useTasksTranslation();
  const { t: ta } = useApprovalsTranslation();
  const pick = usePick();

  function value(row: ConditionRow, field: FormField): string {
    const number = /^-?\d+$/.test(row.value) ? Number(row.value) : null;
    switch (field.field_type) {
      case 'SINGLE_CHOICE':
        return row.value
          .split(/[,،]\s*/)
          .map((code) => {
            const option = field.options?.find((item) => item.code === code);
            return option ? pick(option.label_ar, option.label_en) : t('rule.cond.gone');
          })
          .join(t('rule.separator'));
      case 'YES_NO':
        return ta(row.value === 'true' ? 'rd.answer.yes' : 'rd.answer.no');
      case 'AMOUNT':
        return number === null ? row.value : `${formatUnits(number, 2, true)} ${ta('rd.answer.sar')}`;
      case 'DATE':
        return t('rule.cond.days_ahead', { n: row.value });
      default:
        return number === null ? row.value : formatUnits(number, field.decimals ?? 0, true);
    }
  }

  return (condition: unknown, sources: readonly Source[], loading: boolean): string | null => {
    const model = conditionModel(condition as Record<string, unknown> | null);
    if (model.kind === 'complex') return t('rule.cond.complex');
    if (model.rows.length === 0) return null;
    const parts = model.rows.map((row) => {
      const source = sources.find((item) => item.path === row.field);
      if (!source) return t(loading ? 'rule.names_loading' : row.field ? 'rule.cond.unknown' : 'rule.cond.unfinished');
      const name = pick(source.field.label_ar, source.field.label_en);
      return t(`rule.cond.${row.op}`, { name, value: value(row, source.field) });
    });
    return parts.join(t(model.join === 'all' ? 'rule.cond.and' : 'rule.cond.or'));
  };
}
