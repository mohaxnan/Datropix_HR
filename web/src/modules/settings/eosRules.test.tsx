import { screen, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import type { Schemas } from '@datropix/api-client';
import { grantedPermissions, PERMISSION } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
import { renderScreen } from '@/test/fakeApi';
import { type EosRules, type EosRulesVersion, LAW, aboveLaw, belowLaw, differing, isSaved, policiesOf, readRules, rebased, replacedBy, standing, startFrom, takenBack, usedOn, versionOn } from './eosRulesModel';
import { SECTIONS } from './settingsSections';
import { EosRulesPage } from './SettingsViewPages';

vi.setConfig({ testTimeout: 20_000 });

const def = SECTIONS.find(({ href }) => href === '/admin/settings/eos')!;
const version = (id: string, effective_from: string, patch: Partial<EosRules> = {}): EosRulesVersion => ({ id, effective_from, rules: { ...LAW, ...patch }, below_law: [], above_law: aboveLaw({ ...LAW, ...patch }), used_by: { drafts: 0, sent: 0, confirmed: 0, paid: 0 }, needs_verification: false, created_at: '2026-01-01T00:00:00Z' });

describe('a version of the end-of-service rules (T-0290)', () => {
  it('finds what is below the law as the server does', () => {
    const below = (patch: Partial<EosRules>) => belowLaw({ ...LAW, ...patch });
    expect(below({})).toEqual([]);
    expect(below({ first_rate_bp: 4999, after_rate_bp: 9999, days_per_year: 366, leave_days_per_month: 31 })).toEqual(['days_per_year', 'first_rate_bp', 'after_rate_bp', 'leave_days_per_month']);
    // No first years at all: the later rate counts from the start, so the first one does not matter.
    expect(below({ first_years: 0, first_rate_bp: 0 })).toEqual([]);
    expect(below({ first_years: 6 })).toEqual(['first_years']);
    expect(below({ first_years: 6, first_rate_bp: 6000 })).toEqual([]);
    // A shorter year of the company counts in the employee's favour (q1059-4), and a low rate over too many years names both (q1059-8).
    expect(below({ days_per_year: 360, first_rate_bp: 4932, after_rate_bp: 9864 })).toEqual([]);
    expect(below({ days_per_year: 360, first_rate_bp: 4931, after_rate_bp: 9863 })).toEqual(['first_rate_bp', 'after_rate_bp']);
    expect(below({ first_years: 10, first_rate_bp: 4000 })).toEqual(['first_years', 'first_rate_bp']);
    expect(below({ first_years: 5, first_rate_bp: 4000 })).toEqual(['first_rate_bp']);
    expect(below({ days_per_year: 360, resignation_tiers: [LAW.resignation_tiers[0]!, { ...LAW.resignation_tiers[1]!, min_years: 3 }, ...LAW.resignation_tiers.slice(2)] })).toEqual(['resignation_tiers']);
    expect(below({ wage_components: ['BASIC', 'HOUSING'], leave_wage_components: ['BASIC'] })).toEqual(['wage_components', 'leave_wage_components']);
    const [none, third, twoThirds, whole] = LAW.resignation_tiers as [Schemas['ResignationTier'], Schemas['ResignationTier'], Schemas['ResignationTier'], Schemas['ResignationTier']];
    expect(below({ resignation_tiers: [none, third, whole] })).toEqual(['resignation_tiers']);
    expect(below({ resignation_tiers: [none, { ...third, exceeding: true }, twoThirds, whole] })).toEqual(['resignation_tiers']);
    expect(below({ resignation_tiers: [none, third, { ...twoThirds, exceeding: false }, whole] })).toEqual([]);
    expect(below({ awards: { ...LAW.awards, RETIREMENT: 'RESIGNATION_TIERS', RESIGNATION: 'NONE', PROBATION: 'FULL' } })).toEqual(['awards.RESIGNATION', 'awards.RETIREMENT']);
    expect([policiesOf('RETIREMENT'), policiesOf('RESIGNATION'), policiesOf('PROBATION')]).toEqual([['FULL'], ['RESIGNATION_TIERS', 'FULL'], ['NONE', 'RESIGNATION_TIERS', 'FULL']]);
  });

  it('starts from the version of the day, with the legal minimum in the place of what is below it', () => {
    const versions = [version('a', '2005-01-01', { first_rate_bp: 4000, days_per_year: 360 }), version('b', '2026-01-01')];
    expect([versionOn(versions, '2025-12-31')?.id, versionOn(versions, '2026-01-01')?.id, versionOn(versions, '2000-01-01')?.id]).toEqual(['a', 'b', 'a']);
    const { values, raised } = startFrom(versions[0], '2025-06-01');
    expect(raised).toEqual(['first_rate_bp']);
    expect(values).toMatchObject({ first_rate_bp: '50', days_per_year: '360' });
    expect(readRules(values).input).toMatchObject({ effective_from: '2025-06-01', rules: { ...LAW, days_per_year: 360 } });
  });

  it('a corrected version only stays readable: the newest of its day counts, and the uses are added up (0166)', () => {
    const use = (drafts: number, paid: number) => ({ drafts, sent: 0, confirmed: 0, paid });
    const first = { ...version('a', '2026-01-01'), replaced_by_id: 'b', used_by: use(1, 2) };
    const second = { ...version('b', '2026-01-01', { first_rate_bp: 6000 }), replaces_id: 'a', correction_reason: 'the first rate', replaced_by_id: 'c', used_by: use(1, 0) };
    const third = { ...version('c', '2026-01-01', { first_rate_bp: 7000 }), replaces_id: 'b', correction_reason: 'once again', used_by: use(0, 1) };
    const all = [first, second, third, version('d', '2026-06-01')];
    expect(standing(all).map(({ id }) => id)).toEqual(['c', 'd']);
    expect([versionOn(all, '2026-02-01')?.id, versionOn(all, '2020-01-01')?.id]).toEqual(['c', 'c']);
    expect(replacedBy(all, third).map(({ id }) => id)).toEqual(['b', 'a']);
    expect(usedOn(all, third)).toEqual({ drafts: 2, sent: 0, confirmed: 0, paid: 3 });
    const { values } = startFrom(third, '2026-01-01');
    expect(readRules({ ...values, reason: ' short ' }, third).errors).toEqual({ correction_reason: 'reason' });
    const sent = readRules({ ...values, first_rate_bp: '80', reason: ' the rate was wrong ' }, third).input!;
    expect(sent).toMatchObject({ replaces_id: 'c', correction_reason: 'the rate was wrong', effective_from: '2026-01-01' });
    expect(isSaved(all, sent)).toBe(false);
    const saved = { ...version('e', '2026-01-01', { first_rate_bp: 8000 }), replaces_id: 'c', correction_reason: 'the rate was wrong' };
    expect([isSaved([...all, saved], sent), isSaved([...all, { ...saved, correction_reason: 'another reason' }], sent)]).toEqual([true, false]);
  });

  it('names what the company had given above the law and a correction takes back (q1079-5)', () => {
    const more = version('a', '2026-01-01', { first_rate_bp: 7500, days_per_year: 360, awards: { ...LAW.awards, PROBATION: 'FULL' } });
    expect(more.above_law).toEqual(['days_per_year', 'first_rate_bp', 'awards.PROBATION']);
    const { values } = startFrom(more, '2026-01-01');
    expect(takenBack(more, values)).toEqual([]);
    expect(takenBack(more, { ...values, first_rate_bp: '80' })).toEqual([]);
    expect(takenBack(more, { ...values, first_rate_bp: '60', days_per_year: '365', awards: { ...values.awards, PROBATION: 'NONE' } })).toEqual(['days_per_year', 'first_rate_bp', 'awards.PROBATION']);
    // While a number cannot be read nothing is said of it.
    expect(takenBack(more, { ...values, first_rate_bp: '' })).toEqual([]);
    const tiers = version('b', '2026-01-01', { resignation_tiers: [LAW.resignation_tiers[0]!, { min_years: 1, numerator: 1, denominator: 1, exceeding: false }] });
    const form = startFrom(tiers, '2026-01-01').values;
    const years = (text: string) => ({ ...form, tiers: [form.tiers[0]!, { ...form.tiers[1]!, years: text }] });
    expect([takenBack(tiers, years('')), takenBack(tiers, years('2'))]).toEqual([[], ['resignation_tiers']]);
  });

  it('another base changes every value that was not typed, and only those (q1083-1)', () => {
    const today = version('a', '2005-01-01');
    const later = version('b', '2028-01-01', { after_rate_bp: 15_000, resignation_tiers: [LAW.resignation_tiers[0]!, { min_years: 1, numerator: 1, denominator: 1, exceeding: false }], awards: { ...LAW.awards, PROBATION: 'FULL', ART_80_DISMISSAL: 'FULL' } });
    const start = rebased(today, '');
    const typed = { ...start, values: { ...start.values, reason: 'why', first_rate_bp: '60', awards: { ...start.values.awards, PROBATION: 'NONE' as const } }, typed: ['first_rate_bp', 'awards.PROBATION'] };
    const moved = rebased(later, '2028-01-01', typed);
    expect(moved.values).toMatchObject({ effective_from: '2028-01-01', reason: 'why', first_rate_bp: '60', after_rate_bp: '150', awards: { PROBATION: 'NONE', ART_80_DISMISSAL: 'FULL' } });
    expect(moved.values.tiers).toHaveLength(2);
    expect(differing(later, moved.values).fields).toEqual(['first_rate_bp', 'awards.PROBATION']);
    // The minimum stands in for what is below it, except where he typed a value himself.
    const low = version('c', '2020-01-01', { first_rate_bp: 4000, after_rate_bp: 9000 });
    expect(rebased(low, '2020-02-01', typed)).toMatchObject({ raised: ['after_rate_bp'], values: { first_rate_bp: '60', after_rate_bp: '100' } });
    expect(differing(low, rebased(low, '2020-02-01').values).fields).toEqual(['first_rate_bp', 'after_rate_bp']);
    expect(differing(low, { ...rebased(low, '2020-02-01').values, after_rate_bp: '' }).fields).toEqual(['first_rate_bp']);
  });

  it('says what cannot be read before it speaks of the law', () => {
    const { values } = startFrom(undefined, '2027-01-01');
    expect(readRules({ ...values, first_rate_bp: 'x', first_years: '' }).errors).toEqual({ first_rate_bp: 'percent', first_years: 'required' });
    expect(readRules({ ...values, tiers: [...values.tiers, { years: '10', exceeding: false, share: '1/1' }] }).errors).toEqual({ 'tier.4': 'tierOrder' });
    expect(readRules({ ...values, after_rate_bp: '99.5' }).errors).toEqual({ after_rate_bp: 'belowLaw' });
  });
});

describe('adding a version on the settings page (T-0290)', () => {
  const show = (permissions: string[], extra: RequestHandler[] = []) =>
    renderScreen(<EosRulesPage def={def} framed />, { client: createMockApiClient([...extra, ...createSettingsHandlers()]), permissions: grantedPermissions(permissions), locale: 'en' });
  const RIGHTS = [PERMISSION.eosRead, PERMISSION.eosRuleManage];
  type User = ReturnType<typeof show>['user'];
  const open = async (user: User, day = '2027-03-01') => {
    await user.click(await screen.findByRole('button', { name: 'Add a version' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/In force from/), day);
    return dialog;
  };
  const rate = /For each of the first years/;
  const type = async (user: User, field: HTMLElement, text: string) => {
    await user.clear(field);
    await user.type(field, text);
  };

  it('without the right: who adds one, and no button', async () => {
    show([PERMISSION.eosRead]);
    expect(await screen.findByText(/added and corrected by whoever has the permission/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Add a version' })).toBeNull();
  });

  it('shows the minimum beside the value, refuses less, and saves more', async () => {
    const { user } = show(RIGHTS);
    const dialog = await open(user);
    expect(dialog.getByText(/whose last working day is .*01 Mar 2027 or later/)).toBeInTheDocument();
    expect(dialog.getByText('Legal minimum: 50%, half a month, for a year of 365 days (Article 84).')).toBeInTheDocument();
    await type(user, dialog.getByLabelText(rate), '40');
    await user.click(dialog.getByRole('button', { name: 'Save the version' }));
    expect(await dialog.findByText('This value gives less than the legal minimum.')).toBeInTheDocument();
    await type(user, dialog.getByLabelText(rate), '75');
    await user.click(dialog.getByRole('button', { name: 'Save the version' }));
    expect(await screen.findByText(/is saved. Recalculate the draft settlements/)).toBeInTheDocument();
    expect(screen.getByText("75 % of a month's wage per year")).toBeInTheDocument();
  });

  it('a taken day is said at the day; what the server refuses stands at its field', async () => {
    let below = false;
    const { user } = show(RIGHTS, [
      http.post('*/v1/eos/rules', () => (below ? HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'x', details: [{ field: 'rules.awards.PROBATION', code: 'BELOW_LEGAL_MINIMUM' }] } }, { status: 400 }) : undefined)),
    ]);
    const dialog = await open(user, '2005-01-01');
    await type(user, dialog.getByLabelText(rate), '60');
    await user.click(dialog.getByRole('button', { name: 'Save the version' }));
    expect(await dialog.findByText(/There is a version from that day with other values than yours/)).toBeInTheDocument();
    below = true;
    await user.click(dialog.getByRole('button', { name: 'Save the version' }));
    expect(await dialog.findByText('This value gives less than the legal minimum.')).toBeInTheDocument();
    expect(dialog.getByLabelText(/probation/i)).toHaveAttribute('aria-invalid', 'true');
  });

  it('a lost answer: found in the list is saved; not found is said, and nothing is saved twice', async () => {
    const server = createMockApiClient(createSettingsHandlers());
    let arrives = false;
    let sent = 0;
    const { user } = show(RIGHTS, [
      http.get('*/v1/eos/rules', async () => HttpResponse.json((await server.GET('/v1/eos/rules')).data)),
      http.post('*/v1/eos/rules', async ({ request }) => {
        sent += 1;
        if (arrives) await server.POST('/v1/eos/rules', { body: (await request.json()) as Schemas['EosRulesInput'] });
        return HttpResponse.error();
      }),
    ]);
    const dialog = await open(user);
    await user.click(dialog.getByRole('button', { name: 'Save the version' }));
    expect(await dialog.findByText(/the version is not in the list so far/)).toBeInTheDocument();
    arrives = true;
    await user.click(dialog.getByRole('button', { name: 'Save the version' }));
    expect(await screen.findByText(/is saved. Recalculate the draft settlements/)).toBeInTheDocument();
    expect(sent).toBe(2);
    expect((await server.GET('/v1/eos/rules')).data!.items).toHaveLength(2);
  });

  const correct = async (user: User) => {
    await user.click(await screen.findByRole('button', { name: /^Correct this version, in force from/ }));
    return within(await screen.findByRole('dialog'));
  };
  const save = (dialog: ReturnType<typeof within>) => dialog.getByRole('button', { name: 'Save the correction' });

  it('corrects a version for its own day: what it touches is said before, the reason is asked, the old one stays readable', async () => {
    const { user } = show(RIGHTS);
    const dialog = await correct(user);
    expect(dialog.queryByLabelText(/In force from/)).toBeNull();
    expect((await dialog.findByText('Drafts:')).closest('dt')).toHaveTextContent('Drafts: 2');
    expect(dialog.getAllByText(/^They keep their amounts/)).toHaveLength(2);
    await user.click(save(dialog));
    expect(await dialog.findByText('This field is required.')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/Reason for the correction/), 'the first rate was wrong');
    await user.click(save(dialog));
    expect(await dialog.findByText(/Nothing differs from the version/)).toBeInTheDocument();
    await type(user, dialog.getByLabelText(rate), '75');
    await user.click(save(dialog));
    expect(await screen.findByText(/is corrected. Recalculate the draft settlements/)).toBeInTheDocument();
    expect(screen.getAllByRole('heading', { level: 3, name: /^Version from/ })).toHaveLength(1);
    expect(screen.getByText('the first rate was wrong')).toBeInTheDocument();
    expect(screen.getByText('What this correction replaced (1 version)')).toBeInTheDocument();
  });

  it('a day that is taken offers the correction, and keeps what was typed', async () => {
    const { user } = show(RIGHTS);
    const dialog = await open(user, '2005-01-01');
    await type(user, dialog.getByLabelText(rate), '60');
    await user.click(dialog.getByRole('button', { name: 'Correct that version' }));
    expect(dialog.getByLabelText(/Reason for the correction/)).toHaveFocus();
    expect(dialog.getByLabelText(rate)).toHaveValue('60');
  });

  it('a correction whose answer was lost is found; one of somebody else is not taken for his own', async () => {
    const server = createMockApiClient(createSettingsHandlers());
    let other = false;
    const { user } = show(RIGHTS, [
      http.get('*/v1/eos/rules', async () => HttpResponse.json((await server.GET('/v1/eos/rules')).data)),
      http.post('*/v1/eos/rules', async ({ request }) => {
        const body = (await request.json()) as Schemas['EosRulesInput'];
        if (other) await server.POST('/v1/eos/rules', { body: { ...body, rules: { ...body.rules, first_rate_bp: 9000 } } });
        const { error, response } = await server.POST('/v1/eos/rules', { body });
        return other ? HttpResponse.json(error, { status: response.status }) : HttpResponse.error();
      }),
    ]);
    const fill = async (share: string) => {
      const dialog = await correct(user);
      await type(user, dialog.getByLabelText(rate), share);
      await user.type(dialog.getByLabelText(/Reason for the correction/), 'the first rate was wrong');
      await user.click(save(dialog));
      return dialog;
    };
    await fill('75');
    expect(await screen.findByText(/is corrected. Recalculate the draft settlements/)).toBeInTheDocument();
    other = true;
    const dialog = await fill('80');
    expect(await dialog.findByText(/was corrected while this form was open/)).toBeInTheDocument();
    expect((await server.GET('/v1/eos/rules')).data!.items).toHaveLength(3);
    // He starts again from the newest one, which gives more than the law: lowering that is said before it is saved.
    await user.click(dialog.getByRole('button', { name: 'Cancel' }));
    const newest = await correct(user);
    expect(newest.getByLabelText(rate)).toHaveValue('90');
    await type(user, newest.getByLabelText(rate), '60');
    expect(newest.getByText(/give more than the Labour Law asks for, and you lower or change them: Share for the first years\./)).toBeInTheDocument();
  });

  const later = /For each later year/;
  const withLater = async (start: string) => {
    const server = createMockApiClient(createSettingsHandlers());
    const add = (effective_from: string, patch: Partial<EosRules>) => server.POST('/v1/eos/rules', { body: { effective_from, rules: { ...LAW, ...patch } } });
    await add(start, { after_rate_bp: 15_000 });
    const sent: Array<Schemas['EosRulesInput']> = [];
    const handlers = [
      http.get('*/v1/eos/rules', async () => HttpResponse.json((await server.GET('/v1/eos/rules')).data)),
      http.post('*/v1/eos/rules', async ({ request }) => {
        const body = (await request.json()) as Schemas['EosRulesInput'];
        sent.push(body);
        const { data, error, response } = await server.POST('/v1/eos/rules', { body });
        return HttpResponse.json(data ?? error, { status: response.status });
      }),
    ];
    return { add, sent, handlers };
  };

  it('a value is typed, then a taken day: the correction keeps the later years of that version (q1083-1)', async () => {
    const { sent, handlers } = await withLater('2028-01-01');
    const { user } = show(RIGHTS, handlers);
    await user.click(await screen.findByRole('button', { name: 'Add a version' }));
    const dialog = within(await screen.findByRole('dialog'));
    await type(user, dialog.getByLabelText(rate), '60');
    await user.type(dialog.getByLabelText(/In force from/), '2028-01-01');
    await user.click(await dialog.findByRole('button', { name: 'Correct that version' }));
    expect([dialog.getByLabelText(rate), dialog.getByLabelText(later)].map((field) => (field as HTMLInputElement).value)).toEqual(['60', '150']);
    const changes = within(dialog.getByRole('region', { name: /^What differs from the version from/ }));
    expect(changes.getByText('Share for the first years').closest('div')).toHaveTextContent('Before: 50 %New: 60 %');
    expect(changes.getAllByText(/^New:/)).toHaveLength(1);
    await user.type(dialog.getByLabelText(/Reason for the correction/), 'the first rate was wrong');
    await user.click(save(dialog));
    await screen.findByText(/is corrected. Recalculate the draft settlements/);
    expect(sent[0]!.rules).toMatchObject({ first_rate_bp: 6000, after_rate_bp: 15_000 });
  });

  it('a value is typed, then a later day: the new version follows the one of that day (q1083-1)', async () => {
    const { sent, handlers } = await withLater('2028-01-01');
    const { user } = show(RIGHTS, handlers);
    await user.click(await screen.findByRole('button', { name: 'Add a version' }));
    const dialog = within(await screen.findByRole('dialog'));
    await type(user, dialog.getByLabelText(rate), '60');
    await user.type(dialog.getByLabelText(/In force from/), '2029-01-01');
    // A new version can take back what the one before gave, too: said with the buttons (q1083-8).
    await type(user, dialog.getByLabelText(later), '100');
    expect(dialog.getByText(/you lower or change them: Share for the later years\./)).toBeInTheDocument();
    await type(user, dialog.getByLabelText(later), '150');
    expect(dialog.queryByText(/you lower or change them/)).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'Save the version' }));
    await screen.findByText(/is saved. Recalculate the draft settlements/);
    expect(sent[0]!.rules).toMatchObject({ first_rate_bp: 6000, after_rate_bp: 15_000 });
  });

  it('somebody took the day meanwhile: what was not typed comes from his version, and the list shows the difference (q1083-1)', async () => {
    const { add, handlers } = await withLater('2028-01-01');
    const { user } = show(RIGHTS, handlers);
    const dialog = await open(user, '2027-06-01');
    await type(user, dialog.getByLabelText(rate), '60');
    await add('2027-06-01', { after_rate_bp: 20_000 });
    await user.click(dialog.getByRole('button', { name: 'Save the version' }));
    expect(await dialog.findByText(/There is a version from that day/)).toBeInTheDocument();
    expect(dialog.getByLabelText(later)).toHaveValue('200');
    await user.click(dialog.getByRole('button', { name: 'Correct that version' }));
    expect(dialog.getByLabelText(later)).toHaveValue('200');
    expect(within(dialog.getByRole('region', { name: /^What differs/ })).getAllByText(/^New:/)).toHaveLength(1);
  });

  it('the counts are read again when the form opens, and a removed tier leaves the focus in the form (q1083-3, q1083-5)', async () => {
    let drafts = 2;
    const server = createMockApiClient(createSettingsHandlers());
    const { user } = show(RIGHTS, [
      http.get('*/v1/eos/rules', async () => {
        const items = (await server.GET('/v1/eos/rules')).data!.items.map((one) => ({ ...one, used_by: { ...one.used_by!, drafts } }));
        return HttpResponse.json({ items });
      }),
    ]);
    await screen.findByRole('button', { name: 'Add a version' });
    drafts = 7;
    const dialog = await correct(user);
    expect((await dialog.findByText('Drafts:')).closest('dt')).toHaveTextContent('Drafts: 7');
    expect(dialog.getByText(/unless one is rejected and calculated again/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Remove tier 4' }));
    expect(dialog.getAllByLabelText(/^Years/).at(-1)).toHaveFocus();
    for (const number of [3, 2]) await user.click(dialog.getByRole('button', { name: `Remove tier ${number}` }));
    expect(dialog.getByRole('button', { name: 'Add a tier' })).toHaveFocus();
  });
});
