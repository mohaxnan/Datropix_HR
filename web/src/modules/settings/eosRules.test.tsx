import { screen, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import type { Schemas } from '@datropix/api-client';
import { grantedPermissions, PERMISSION } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
import { renderScreen } from '@/test/fakeApi';
import { type EosRules, type EosRulesVersion, LAW, belowLaw, policiesOf, readRules, startFrom, versionOn } from './eosRulesModel';
import { SECTIONS } from './settingsSections';
import { EosRulesPage } from './SettingsViewPages';

vi.setConfig({ testTimeout: 20_000 });

const def = SECTIONS.find(({ href }) => href === '/admin/settings/eos')!;
const version = (id: string, effective_from: string, patch: Partial<EosRules> = {}): EosRulesVersion => ({ id, effective_from, rules: { ...LAW, ...patch }, below_law: [], needs_verification: false, created_at: '2026-01-01T00:00:00Z' });

describe('a version of the end-of-service rules (T-0290)', () => {
  it('finds what is below the law as the server does', () => {
    const below = (patch: Partial<EosRules>) => belowLaw({ ...LAW, ...patch });
    expect(below({})).toEqual([]);
    expect(below({ first_rate_bp: 4999, after_rate_bp: 9999, days_per_year: 366, leave_days_per_month: 31 })).toEqual(['days_per_year', 'first_rate_bp', 'after_rate_bp', 'leave_days_per_month']);
    // No first years at all: the later rate counts from the start, so the first one does not matter.
    expect(below({ first_years: 0, first_rate_bp: 0 })).toEqual([]);
    expect(below({ first_years: 6 })).toEqual(['first_years']);
    expect(below({ first_years: 6, first_rate_bp: 6000 })).toEqual([]);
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
    expect(await screen.findByText(/added by whoever has the permission/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Add a version' })).toBeNull();
  });

  it('shows the minimum beside the value, refuses less, and saves more', async () => {
    const { user } = show(RIGHTS);
    const dialog = await open(user);
    expect(dialog.getByText(/whose last working day is .*01 Mar 2027 or later/)).toBeInTheDocument();
    expect(dialog.getByText('Legal minimum: 50%, half a month (Article 84).')).toBeInTheDocument();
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
    expect(await dialog.findByText(/There is a version from that day with other values/)).toBeInTheDocument();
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
});
