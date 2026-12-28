import { describe, expect, it } from 'vitest';
import { mockExitPlan, mockPlanLine } from '@/mocks/exitPlansMock';
import { audienceDraftOf, audienceMode, coverage, isStale, newPlan, planActions, planDraftOf, refusalOf, toAudience, validatePlan } from './planModel';

const A = '11111111-1111-4111-8111-111111111111';
const B = '22222222-2222-4222-8222-222222222222';

describe('who an exit plan applies to', () => {
  it('reads the three uses of the shared audience: everyone, named only, by conditions', () => {
    expect(audienceMode({})).toBe('all');
    expect(audienceMode({ exclude: [A] })).toBe('all');
    // Names without a rule: the plan is theirs alone (server `fit`), not "everyone plus them".
    expect(audienceMode({ include: [A] })).toBe('named');
    expect(audienceMode({ include: [A], group_ids: [B] })).toBe('rules');
    expect(audienceMode({ min_service_months: 12 })).toBe('rules');
  });

  it('sends only what the chosen mode means, and keeps the excluded people in every mode', () => {
    const draft = { ...audienceDraftOf({ legal_entity_ids: [A], group_ids: [B], include: [A], exclude: [B], min_service_months: 6 }) };
    expect(toAudience(draft).audience).toEqual({ legal_entity_ids: [A], org_unit_ids: [], min_service_months: 6, role_codes: [], group_ids: [B], include: [A], exclude: [B] });
    expect(toAudience({ ...draft, mode: 'named' }).audience).toEqual({ legal_entity_ids: [], org_unit_ids: [], min_service_months: null, role_codes: [], include: [A], exclude: [B] });
    expect(toAudience({ ...draft, mode: 'all' }).audience).toEqual({ legal_entity_ids: [], org_unit_ids: [], min_service_months: null, role_codes: [], include: [], exclude: [B] });
  });

  it('refuses "named" without a name, "by conditions" without a condition, and months outside 1 to 600', () => {
    const empty = audienceDraftOf(null);
    expect(toAudience({ ...empty, mode: 'named' }).errors).toEqual({ 'audience.include': 'REQUIRED' });
    expect(toAudience({ ...empty, mode: 'rules' }).errors).toEqual({ audience: 'REQUIRED' });
    expect(toAudience({ ...empty, mode: 'rules', months: '0' }).errors).toEqual({ 'audience.min_service_months': 'OUT_OF_RANGE' });
    expect(toAudience({ ...empty, mode: 'rules', months: '٦٠٠' }).audience?.min_service_months).toBe(600);
    // Months typed and then "everyone" chosen: the months are not judged.
    expect(toAudience({ ...empty, mode: 'all', months: 'x' }).errors).toEqual({});
  });
});

describe('an exit plan as a form', () => {
  it('a new plan is checked as a rule is, and carries no event, condition or switch', () => {
    const draft = newPlan();
    expect(validatePlan(draft, null).errors).toMatchObject({ name_ar: 'REQUIRED', name_en: 'REQUIRED', 'lines[0].title': 'REQUIRED', 'lines[0].assignee.role_id': 'REQUIRED' });
    const line = { ...draft.lines[0]!, title: 'استلام العهد', kind: 'SUBJECT_MANAGER' as const };
    const { input } = validatePlan({ ...draft, nameAr: 'خطة', nameEn: 'Plan', lines: [line] }, null);
    expect(input).toMatchObject({ name_ar: 'خطة', name_en: 'Plan', version: null, lines: [{ title: 'استلام العهد', after: null, condition: null, result_to: [] }] });
    expect(Object.keys(input!)).not.toEqual(expect.arrayContaining(['event_code', 'condition', 'enabled']));
  });

  it('an edit sends the version and gives back what the form does not show', () => {
    const plan = mockExitPlan(1, { version: 4, lines: [mockPlanLine('إغلاق الحسابات', { blocks_settlement: true })], audience: { exclude: [A] } });
    const { input, errors } = validatePlan(planDraftOf(plan), plan.version);
    expect(errors).toEqual({});
    expect(input).toMatchObject({ version: 4, audience: { exclude: [A] }, lines: [{ blocks_settlement: true, title: 'إغلاق الحسابات' }] });
  });
});

describe('what a plan allows in its state', () => {
  it('follows the server: publish a draft, default only when published, an archived plan is only restored or copied', () => {
    expect(planActions({ status: 'DRAFT', is_default: false })).toMatchObject({ edit: true, publish: true, unpublish: false, makeDefault: false, archive: true, restore: false });
    expect(planActions({ status: 'PUBLISHED', is_default: false })).toMatchObject({ publish: false, unpublish: true, makeDefault: true, dropDefault: false });
    expect(planActions({ status: 'PUBLISHED', is_default: true })).toMatchObject({ makeDefault: false, dropDefault: true });
    expect(planActions({ status: 'ARCHIVED', is_default: false })).toEqual({
      edit: false, publish: false, unpublish: false, makeDefault: false, dropDefault: false, archive: false, restore: true, duplicate: true,
    });
  });

  it('says what the company is left with', () => {
    expect(coverage([{ status: 'DRAFT', is_default: false }])).toBe('none_published');
    expect(coverage([{ status: 'PUBLISHED', is_default: false }])).toBe('no_default');
    expect(coverage([{ status: 'PUBLISHED', is_default: true }, { status: 'ARCHIVED', is_default: false }])).toBe('covered');
  });

  it('reads the conflicts as the server sends them: the code is in the details', () => {
    expect(isStale({ code: 'CONFLICT', details: [{ field: 'version', code: 'STATE_CHANGED' }] })).toBe(true);
    expect(isStale({ code: 'CONFLICT', details: [{ field: 'status', code: 'NO_CHANGE' }] })).toBe(false);
    expect(refusalOf({ details: [{ field: 'status', code: 'NOT_PUBLISHED' }] })).toBe('NOT_PUBLISHED');
    expect(refusalOf({ details: [{ field: 'is_default', code: 'NO_CHANGE' }] })).toBe('NO_CHANGE');
    expect(refusalOf({ details: [{ field: 'lines[0].template_id', code: 'NOT_FOUND' }] })).toBeNull();
  });
});
