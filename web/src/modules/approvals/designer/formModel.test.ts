import { describe, expect, it } from 'vitest';
import { TYPED_HUNDREDTHS } from '@/test/typedNumbers';
import type { Chain, FormField } from '../approvalsTypes';
import { asApiObject } from '../approvalsTypes';
import {
  chainsUsingField,
  copyField,
  fieldDraft,
  formatUnits,
  isVisible,
  issueKey,
  issueTarget,
  newFieldDraft,
  parseDecimal,
  serverAnswerErrors,
  toAnswers,
  triggerCandidates,
  validateFieldDraft,
} from './formModel';

const choice: FormField = {
  key: 'f1',
  field_type: 'SINGLE_CHOICE',
  label_ar: 'النوع',
  label_en: 'Kind',
  required: true,
  options: [
    { code: 'o1', label_ar: 'نقل', label_en: 'Transport' },
    { code: 'o2', label_ar: 'أخرى', label_en: 'Other' },
  ],
};
const amount: FormField = { key: 'f2', field_type: 'AMOUNT', label_ar: 'المبلغ', label_en: 'Amount', required: true, min: 100, max: 500_000 };
const other: FormField = {
  key: 'f3',
  field_type: 'SHORT_TEXT',
  label_ar: 'وضّح',
  label_en: 'Explain',
  required: true,
  show_if: { field_key: 'f1', option_code: 'o2' },
};
const fields = [choice, amount, other];

describe('numbers', () => {
  it('reads amounts in riyals as halalas, also with Arabic digits and separators', () => {
    expect(parseDecimal('1,250.5', 2)).toBe(125_050);
    expect(parseDecimal('١٢٥٠٫٥٠', 2)).toBe(125_050);
    expect(parseDecimal('12', 0)).toBe(12);
    expect(parseDecimal('1.234', 2)).toBeNull();
    expect(parseDecimal('abc', 2)).toBeNull();
    expect(formatUnits(125_000, 2, true)).toBe('1,250.00');
  });
});

describe('the same rule in every place a number is typed', () => {
  const free: FormField = { ...amount, min: null, max: null };
  const number: FormField = { ...free, field_type: 'NUMBER', decimals: 2 };

  it.each(TYPED_HUNDREDTHS)('%s: an answer, and the limits of a field', (typed, units) => {
    expect(toAnswers([free], { f2: typed }, '2026-12-01')).toEqual(units === null ? { answers: {}, errors: { f2: 'approvals:rd.answer.amount' } } : { answers: { f2: units }, errors: {} });
    expect(toAnswers([number], { f2: typed }, '2026-12-01').errors).toEqual(units === null ? { f2: 'approvals:rd.answer.number' } : {});
    const draft = { ...newFieldDraft('AMOUNT'), label_ar: 'المبلغ', label_en: 'Amount', min: typed };
    const { errors, field } = validateFieldDraft(draft, []);
    expect(errors.min).toBe(units === null ? 'approvals:rd.answer.amount' : undefined);
    if (units !== null) expect(field?.min).toBe(units);
  });

  it('a number without decimals says that it is a whole one', () => {
    expect(toAnswers([{ ...number, decimals: 0 }], { f2: '12.5' }, '2026-12-01').errors).toEqual({ f2: 'approvals:rd.answer.whole' });
    expect(toAnswers([{ ...number, decimals: 0 }], { f2: '1,250' }, '2026-12-01').answers).toEqual({ f2: 1250 });
  });
});

describe('field drafts', () => {
  it('needs both labels and at least two options for a choice field', () => {
    const draft = { ...newFieldDraft('SINGLE_CHOICE'), label_ar: 'النوع', label_en: '' };
    draft.options = [{ code: null, label_ar: 'أ', label_en: 'A' }];
    const { errors, field } = validateFieldDraft(draft, []);
    expect(field).toBeNull();
    expect(errors.label_en).toBe('approvals:form.required');
    expect(errors.options).toBe('approvals:rd.publish.err.options');
  });

  it('turns a valid amount draft into an API field in halalas and back', () => {
    const draft = { ...newFieldDraft('AMOUNT'), label_ar: 'المبلغ', label_en: 'Amount', min: '1', max: '5,000.50' };
    const { field } = validateFieldDraft(draft, []);
    expect(field).toMatchObject({ field_type: 'AMOUNT', min: 100, max: 500_050, key: null, show_if: null });
    expect(fieldDraft(field!)).toMatchObject({ min: '1.00', max: '5000.50' });
  });

  it('refuses a maximum under the minimum', () => {
    const draft = { ...newFieldDraft('NUMBER'), label_ar: 'عدد', label_en: 'Count', min: '10', max: '2' };
    expect(validateFieldDraft(draft, []).errors.max).toBe('approvals:rd.field.err.max_below_min');
  });

  it('links «show only if» to an earlier saved choice field', () => {
    expect(triggerCandidates(fields, 2).map((field) => field.key)).toEqual(['f1']);
    const draft = { ...newFieldDraft('SHORT_TEXT'), label_ar: 'وضّح', label_en: 'Explain', show_if_key: 'f1', show_if_value: 'o2' };
    expect(validateFieldDraft(draft, [choice]).field?.show_if).toEqual({ field_key: 'f1', option_code: 'o2' });
    expect(validateFieldDraft({ ...draft, show_if_value: '' }, [choice]).errors.show_if).toBe('approvals:rd.field.err.show_if');
  });

  it('copies a field without its key and option codes', () => {
    const copy = copyField(choice, '(نسخة)', '(copy)');
    expect(copy.key).toBeNull();
    expect(copy.options?.every((option) => option.code === null)).toBe(true);
    expect(copy.label_en).toBe('Kind (copy)');
  });
});

describe('answers', () => {
  it('shows a conditional field only when its trigger has the value', () => {
    expect(isVisible(other, fields, { f1: 'o1' })).toBe(false);
    expect(isVisible(other, fields, { f1: 'o2' })).toBe(true);
  });

  it('checks required, ranges and skips hidden fields', () => {
    const empty = toAnswers(fields, { f1: '', f2: '', f3: '' }, '2026-12-11');
    expect(empty.errors).toEqual({ f1: 'approvals:form.required', f2: 'approvals:form.required' });
    const low = toAnswers(fields, { f1: 'o1', f2: '0.50', f3: 'ignored' }, '2026-12-11');
    expect(low.errors).toEqual({ f2: 'approvals:rd.answer.range' });
    const ok = toAnswers(fields, { f1: 'o2', f2: '1,250', f3: '  taxi  ' }, '2026-12-11');
    expect(ok.errors).toEqual({});
    expect(ok.answers).toEqual({ f1: 'o2', f2: 125_000, f3: 'taxi' });
  });

  it('maps server answer errors to field keys', () => {
    expect(
      serverAnswerErrors([
        { field: 'answers.f2', code: 'OUT_OF_RANGE' },
        { field: 'answers.f3', code: 'REQUIRED' },
        { field: 'request_type_code', code: 'NOT_FOUND' },
      ]),
    ).toEqual({ f2: 'approvals:rd.answer.range', f3: 'approvals:form.required' });
  });
});

describe('conditions and publish issues', () => {
  it('names the paths whose condition reads a field', () => {
    const chain = (name: string, condition: Record<string, unknown> | null) =>
      ({ name, condition: condition ? asApiObject(condition) : null }) as Chain;
    const chains = [
      chain('Big', { all: [{ field: 'request.f2', op: 'gt', value: 100_000 }] }),
      chain('Any', { any: [{ field: 'request.f20', op: 'eq', value: 1 }] }),
      chain('All', null),
    ];
    expect(chainsUsingField(chains, 'f2')).toEqual(['Big']);
  });

  it('turns issue codes and paths into sentences and targets', () => {
    expect(issueKey({ code: 'NO_FIELDS', path: 'fields' }, false)).toBe('rd.publish.err.no_fields');
    expect(issueKey({ code: 'SOMETHING_NEW', path: '' }, true)).toBe('rd.publish.warn.other');
    expect(issueTarget('chains[abc].condition')).toEqual({ chainId: 'abc' });
    expect(issueTarget('fields[2].options')).toEqual({ fieldIndex: 2 });
  });
});
