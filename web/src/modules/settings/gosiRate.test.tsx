import { screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { Schemas } from '@datropix/api-client';
import { grantedPermissions } from '@/lib/permissions';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { readGosiRate } from './GosiRateDialog';
import { sectionDef } from './settingsSections';
import { GosiRatesPage } from './SettingsViewPages';

// A new version of the insurance rates (T-0280 S2): never changed or deleted afterwards, one per scheme and date.

const rate = (more: Partial<Schemas['GosiRate']> = {}): Schemas['GosiRate'] => ({
  id: 'g1',
  regime: 'SAUDI_NEW',
  effective_from: '2024-07-03',
  employee_rate_bp: 975,
  employer_rate_bp: 1175,
  min_wage: 150_000,
  max_wage: 4_500_000,
  needs_verification: true,
  note: null,
  created_at: '2026-01-01T00:00:00Z',
  ...more,
});
const MAY = ['payroll.run.read', 'payroll.component.manage'];

function open(answer: 'ok' | 'lost' | 'lostSaved' | 'duplicate' = 'ok', codes = MAY) {
  let items = [rate({ id: 'later', effective_from: '2099-01-01', employee_rate_bp: 1100 }), rate()];
  const sent: unknown[] = [];
  const { client } = fakeApi({
    'GET /v1/payroll/gosi-rates': () => jsonResponse(200, { items }),
    'POST /v1/payroll/gosi-rates': ({ body }) => {
      sent.push(body);
      if (answer === 'duplicate') return errorResponse(409, 'CONFLICT', [{ field: 'effective_from', code: 'DUPLICATE' }]);
      if (answer === 'lost') return errorResponse(503, 'SERVICE_UNAVAILABLE');
      const created = rate({ ...(body as Schemas['GosiRateInput']), id: 'new', needs_verification: false });
      items = [created, ...items];
      return answer === 'ok' ? jsonResponse(201, created) : errorResponse(503, 'SERVICE_UNAVAILABLE');
    },
  });
  return { sent, ...renderScreen(<GosiRatesPage def={sectionDef('PAY_COMPONENTS')!} framed />, { client, permissions: grantedPermissions(codes) }) };
}

async function fill(user: ReturnType<typeof open>['user']) {
  await user.click(await screen.findByRole('button', { name: 'إضافة إصدار' }));
  const dialog = within(await screen.findByRole('dialog', { name: 'إصدار جديد لنسب التأمينات' }));
  await user.selectOptions(dialog.getByRole('combobox', { name: /النظام/ }), 'سعودي (النظام الجديد)');
  await user.type(dialog.getByLabelText(/يسري من/), '2027-07-01');
  const share = dialog.getByRole('textbox', { name: /حصة الموظف/ });
  // The figures in force today, not those of a version that starts later.
  expect(share).toHaveValue('9.75');
  await user.clear(share);
  await user.type(share, '١٠٫٢٥');
  return dialog;
}
const save = (dialog: Awaited<ReturnType<typeof fill>>) => dialog.getByRole('button', { name: 'احفظ الإصدار' });

describe('a new version of the insurance rates', () => {
  it('starts from the figures of today and is sent as the server keeps them', async () => {
    const { sent, user } = open();
    await user.click(save(await fill(user)));
    expect(await screen.findByText(/^حُفظ إصدار «سعودي \(النظام الجديد\)»/)).toBeInTheDocument();
    expect(sent).toEqual([{ regime: 'SAUDI_NEW', effective_from: '2027-07-01', employee_rate_bp: 1025, employer_rate_bp: 1175, min_wage: 150_000, max_wage: 4_500_000, note: null }]);
    expect(screen.getByText('10.25 %')).toBeInTheDocument();
  });

  it('is found in the list after a lost answer', async () => {
    const { user } = open('lostSaved');
    await user.click(save(await fill(user)));
    expect(await screen.findByText(/^حُفظ إصدار/)).toBeInTheDocument();
  });

  it('says that it is not there after a lost answer, and keeps the form', async () => {
    const { user } = open('lost');
    const dialog = await fill(user);
    await user.click(save(dialog));
    expect(await dialog.findByText(/والإصدار غير موجود في القائمة/)).toBeInTheDocument();
    expect(dialog.getByRole('textbox', { name: /حصة الموظف/ })).toHaveValue('١٠٫٢٥');
  });

  it('puts "there is one from that date" at the date', async () => {
    const { user } = open('duplicate');
    const dialog = await fill(user);
    await user.click(save(dialog));
    expect(await dialog.findByText(/لهذا النظام إصدار يبدأ في هذا التاريخ/)).toBeInTheDocument();
    await waitFor(() => expect(dialog.getByLabelText(/يسري من/)).toHaveFocus());
  });

  it('is offered only to who may change the pay components', async () => {
    open('ok', ['payroll.run.read']);
    expect(await screen.findAllByText('سعودي (النظام الجديد)')).not.toHaveLength(0);
    expect(screen.queryByRole('button', { name: 'إضافة إصدار' })).toBeNull();
  });

  it('checks the limits before it is sent', () => {
    const values = { regime: 'NON_SAUDI', effective_from: '2027-01-01', employee_rate_bp: '0', employer_rate_bp: '2', min_wage: '0', max_wage: '45,000', note: '' } as const;
    expect(readGosiRate(values).input).toMatchObject({ employee_rate_bp: 0, employer_rate_bp: 200, min_wage: 0, max_wage: 4_500_000, note: null });
    expect(readGosiRate({ ...values, employee_rate_bp: '100.01', max_wage: '0' }).errors).toEqual({ employee_rate_bp: 'share', max_wage: 'amount' });
    expect(readGosiRate({ ...values, min_wage: '50000' }).errors).toEqual({ min_wage: 'order' });
    expect(readGosiRate({ ...values, regime: '', effective_from: '', note: 'x'.repeat(501) }).errors).toEqual({ regime: 'required', effective_from: 'required', note: 'note' });
  });
});
