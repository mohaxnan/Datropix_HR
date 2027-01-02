import { screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { Schemas } from '@datropix/api-client';
import { grantedPermissions } from '@/lib/permissions';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { lockedMonth, readGosiRate } from './GosiRateDialog';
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
  counts_commission: false,
  needs_verification: true,
  next_entered_from: null,
  note: null,
  created_at: '2026-01-01T00:00:00Z',
  ...more,
});
const NO_SPLIT = { ANNUITIES: { employee: '', employer: '' }, SANED: { employee: '', employer: '' }, HAZARDS: { employee: '', employer: '' } };
const MAY = ['payroll.run.read', 'payroll.component.manage'];

function open(answer: 'ok' | 'lost' | 'lostSaved' | 'duplicate' | 'arrivedLate' = 'ok', codes = MAY, locked: string[] = []) {
  let items = [rate({ id: 'later', effective_from: '2099-01-01', employee_rate_bp: 1100 }), rate()];
  const sent: unknown[] = [];
  /** The list cannot be read while this is set. */
  const list = { down: false };
  const { client, requests } = fakeApi({
    'GET /v1/payroll/gosi-rates': () => (list.down ? errorResponse(503, 'SERVICE_UNAVAILABLE') : jsonResponse(200, { items })),
    'GET /v1/payroll/runs': () => jsonResponse(200, { items: locked.map((month) => ({ id: month, month, period_end: `${month}-28` })), page: { has_more: false, next_cursor: null } }),
    'POST /v1/payroll/gosi-rates': ({ body }) => {
      sent.push(body);
      if (answer === 'duplicate') return errorResponse(409, 'CONFLICT', [{ field: 'effective_from', code: 'DUPLICATE' }]);
      if (answer === 'arrivedLate' && sent.length > 1) {
        // The first one was saved after the reader had looked for it.
        items = [rate({ ...(sent[0] as Schemas['GosiRateInput']), counts_commission: false, id: 'late' }), ...items];
        return errorResponse(409, 'CONFLICT', [{ field: 'effective_from', code: 'DUPLICATE' }]);
      }
      if (answer === 'lost' || answer === 'arrivedLate') return errorResponse(503, 'SERVICE_UNAVAILABLE');
      const created = rate({ ...(body as Schemas['GosiRateInput']), counts_commission: false, id: 'new', needs_verification: false });
      items = [created, ...items];
      return answer === 'ok' ? jsonResponse(201, created) : errorResponse(503, 'SERVICE_UNAVAILABLE');
    },
  });
  return { sent, list, requests, ...renderScreen(<GosiRatesPage def={sectionDef('PAY_COMPONENTS')!} framed />, { client, permissions: grantedPermissions(codes) }) };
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

it('the note the server writes on the first rates is read in Arabic, and a typed note as it was typed', async () => {
  const { client } = fakeApi({
    'GET /v1/payroll/gosi-rates': () =>
      jsonResponse(200, { items: [rate({ note: 'Commonly published rate seeded by the system: verify against GOSI before production use.' }), rate({ id: 'g2', regime: 'NON_SAUDI', note: 'GOSI circular 12' })] }),
  });
  renderScreen(<GosiRatesPage def={sectionDef('PAY_COMPONENTS')!} framed />, { client, permissions: grantedPermissions(MAY) });
  expect(await screen.findByText(/^نسبة منشورة أضافها النظام عند البداية/)).toBeInTheDocument();
  expect(screen.queryByText(/Commonly published/)).toBeNull();
  expect(screen.getByText('GOSI circular 12')).toBeInTheDocument();
});

describe('a new version of the insurance rates', () => {
  it('starts from the figures of today and is sent as the server keeps them', async () => {
    const { sent, user } = open();
    await user.click(save(await fill(user)));
    expect(await screen.findByText(/^حُفظ إصدار «سعودي \(النظام الجديد\)»/)).toBeInTheDocument();
    expect(sent).toEqual([{ regime: 'SAUDI_NEW', effective_from: '2027-07-01', employee_rate_bp: 1025, employer_rate_bp: 1175, min_wage: 150_000, max_wage: 4_500_000, note: null, counts_commission: false }]);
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

  it('a version of the reader that arrived late is said to be saved, not refused (q985-8)', async () => {
    const { user } = open('arrivedLate');
    const dialog = await fill(user);
    await user.click(save(dialog));
    await dialog.findByText(/والإصدار غير موجود في القائمة/);
    await user.click(save(dialog));
    expect(await screen.findByText(/^حُفظ إصدار/)).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByText('10.25 %')).toBeInTheDocument();
  });

  it('one that arrived late with other figures than typed now is shown in the list and not said to be saved', async () => {
    const { user } = open('arrivedLate');
    const dialog = await fill(user);
    await user.click(save(dialog));
    await dialog.findByText(/والإصدار غير موجود في القائمة/);
    const share = dialog.getByRole('textbox', { name: /حصة الموظف/ });
    await user.clear(share);
    await user.type(share, '11.5');
    await user.click(save(dialog));
    expect(await dialog.findByText(/وأرقامه غير ما كتبته/)).toBeInTheDocument();
    expect(screen.getByText('10.25 %')).toBeInTheDocument();
  });

  it('does not say "another date" while it cannot read whose version it is', async () => {
    const { user, list } = open('duplicate');
    const dialog = await fill(user);
    list.down = true;
    await user.click(save(dialog));
    expect(await dialog.findByText(/قد يكون إصدارك وصل متأخرًا\. احفظ مرة أخرى قبل أن تختار تاريخًا آخر/)).toBeInTheDocument();
  });

  // Server: any date is taken, a locked run is never calculated again, and the lock sends a run whose pay changed back (B4).
  it('says that locked months stay as they are, before and after saving, as the page does', async () => {
    const { user } = open();
    expect(await screen.findByText(/وتبقى الشهور المقفلة على نسبها/)).toBeInTheDocument();
    const dialog = await fill(user);
    expect(dialog.getByText(/في كل مسير غير مقفل ينتهي شهره.*الشهور المقفلة تبقى كما هي، حتى لو بدأ الإصدار قبلها/)).toBeInTheDocument();
    await user.click(save(dialog));
    expect(await screen.findByText(/والمرسل أو المعتمد إذا تغيّر فيه راتب موظف لا يُقفل، بل يعود محسوبًا.*المقفل لا يتغيّر/)).toBeInTheDocument();
  });

  it('names the locked month that the chosen date reaches', async () => {
    const { user, requests } = open('ok', MAY, ['2027-08', '2027-07', '2027-05']);
    const dialog = await fill(user);
    expect(await dialog.findByText(/هذا التاريخ يشمل مسيرات مقفلة، آخرها مسير .*2027/)).toBeInTheDocument();
    const date = dialog.getByLabelText(/يسري من/);
    await user.clear(date);
    await user.type(date, '2027-09-01');
    expect(dialog.queryByText(/يشمل مسيرات مقفلة/)).toBeNull();
    expect(requests.some(({ path, query }) => path === '/v1/payroll/runs' && query.get('status') === 'LOCKED')).toBe(true);
  });

  it('reads every page of the locked runs', async () => {
    const run = (month: string) => ({ id: month, month, period_end: `${month}-28` });
    const { client } = fakeApi({
      'GET /v1/payroll/gosi-rates': () => jsonResponse(200, { items: [rate()] }),
      'GET /v1/payroll/runs': ({ query }) =>
        query.get('cursor') ? jsonResponse(200, { items: [run('2027-07')], page: { has_more: false, next_cursor: null } }) : jsonResponse(200, { items: [run('2027-01')], page: { has_more: true, next_cursor: 'two' } }),
    });
    const { user } = renderScreen(<GosiRatesPage def={sectionDef('PAY_COMPONENTS')!} framed />, { client, permissions: grantedPermissions(MAY) });
    expect(await (await fill(user)).findByText(/آخرها مسير يوليو 2027/)).toBeInTheDocument();
  });

  it('counts the locked months from the date to the next version of the same scheme', () => {
    const runs = ['2027-01', '2027-02', '2027-03'].map((month) => ({ month, period_end: `${month}-28` }));
    const at = (effective_from: string, next?: string) => lockedMonth(runs, next ? [rate({ effective_from: next })] : [], { regime: 'SAUDI_NEW', effective_from });
    expect(at('2027-01-15')).toBe('2027-03');
    expect(at('2027-01-15', '2027-02-01')).toBe('2027-01');
    expect(at('2027-03-29')).toBeNull();
    expect(at('')).toBeNull();
  });

  it('takes the two rates by branch, and only when they add up', async () => {
    const { sent, user } = open();
    const dialog = await fill(user);
    await user.click(dialog.getByRole('checkbox', { name: /بحسب الفرع/ }));
    await user.click(save(dialog));
    expect(dialog.getByText(/أدخل نسبة فرع واحد على الأقل/)).toBeInTheDocument();
    for (const [name, value] of [['المعاشات: حصة الموظف', '9.5'], ['المعاشات: حصة صاحب العمل', '9'], ['ساند (التعطل عن العمل): حصة الموظف', '٠٫٧٥'], ['ساند (التعطل عن العمل): حصة صاحب العمل', '0.75'], ['الأخطار المهنية: حصة صاحب العمل', '1']] as const) {
      await user.type(dialog.getByRole('textbox', { name: new RegExp(`^${name.replace(/[()]/g, '\\$&')}`) }), value);
    }
    await user.click(save(dialog));
    const hazards = dialog.getByRole('textbox', { name: /^الأخطار المهنية: حصة صاحب العمل/ });
    expect(dialog.getByText(/مجموع الفروع لا يساوي/)).toBeInTheDocument();
    expect(sent).toHaveLength(0);
    await user.clear(hazards);
    await user.type(hazards, '2');
    await user.click(save(dialog));
    expect(await screen.findByText(/^حُفظ إصدار/)).toBeInTheDocument();
    expect(sent[0]).toMatchObject({
      branches: [
        { branch: 'ANNUITIES', employee_rate_bp: 950, employer_rate_bp: 900 },
        { branch: 'SANED', employee_rate_bp: 75, employer_rate_bp: 75 },
        { branch: 'HAZARDS', employee_rate_bp: 0, employer_rate_bp: 200 },
      ],
    });
    expect(screen.getByText(/^المعاشات: الموظف 9\.5.*صاحب العمل 9/)).toBeInTheDocument();
  });

  it('is offered only to who may change the pay components', async () => {
    open('ok', ['payroll.run.read']);
    expect(await screen.findAllByText('سعودي (النظام الجديد)')).not.toHaveLength(0);
    expect(screen.queryByRole('button', { name: 'إضافة إصدار' })).toBeNull();
  });

  it('checks the limits before it is sent', () => {
    const values = { regime: 'NON_SAUDI', effective_from: '2027-01-01', employee_rate_bp: '0', employer_rate_bp: '2', min_wage: '0', max_wage: '45,000', note: '', split: false, branches: NO_SPLIT, counts_commission: null } as const;
    expect(readGosiRate(values).input).toMatchObject({ employee_rate_bp: 0, employer_rate_bp: 200, min_wage: 0, max_wage: 4_500_000, note: null });
    expect(readGosiRate({ ...values, employee_rate_bp: '100.01', max_wage: '0' }).errors).toEqual({ employee_rate_bp: 'share', max_wage: 'amount' });
    expect(readGosiRate({ ...values, min_wage: '50000' }).errors).toEqual({ min_wage: 'order' });
    expect(readGosiRate({ ...values, regime: '', effective_from: '', note: 'x'.repeat(501) }).errors).toEqual({ regime: 'required', effective_from: 'required', note: 'note' });
  });
});

describe('the fixed commission in the contribution wage (T-0291 S-E)', () => {
  const COUNTS = 'تدخل في أجر الاشتراك';
  /** A company whose lists and refusals are given; what is posted is stored as the server does. */
  function company(items: Array<Schemas['GosiRate']>, { refuse, locked = [] }: { refuse?: () => Response | null; locked?: string[] } = {}) {
    const sent: Array<Schemas['GosiRateInput']> = [];
    const { client } = fakeApi({
      'GET /v1/payroll/gosi-rates': () => jsonResponse(200, { items }),
      'GET /v1/payroll/runs': () => jsonResponse(200, { items: locked.map((month) => ({ id: month, month, period_end: `${month}-28` })), page: { has_more: false, next_cursor: null } }),
      'POST /v1/payroll/gosi-rates': ({ body }) => {
        sent.push(body as Schemas['GosiRateInput']);
        const refused = refuse?.();
        if (refused) return refused;
        const input = body as Schemas['GosiRateInput'];
        const created = rate({ ...input, counts_commission: input.counts_commission ?? false, id: `new-${sent.length}`, needs_verification: false });
        items = [created, ...items];
        return jsonResponse(201, created);
      },
    });
    return { sent, ...renderScreen(<GosiRatesPage def={sectionDef('PAY_COMPONENTS')!} framed />, { client, permissions: grantedPermissions(MAY) }) };
  }
  const three = () => [rate({ id: 'a', regime: 'SAUDI_LEGACY' }), rate({ id: 'b' }), rate({ id: 'c', regime: 'NON_SAUDI', employee_rate_bp: 0, employer_rate_bp: 200 })];
  async function begin(user: ReturnType<typeof company>['user'], day: string) {
    await user.click(await screen.findByRole('button', { name: 'إضافة إصدار' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(dialog.getByRole('combobox', { name: /النظام/ }), 'SAUDI_NEW');
    await user.type(dialog.getByLabelText(/يسري من/), day);
    return dialog;
  }
  const box = (dialog: Awaited<ReturnType<typeof begin>>) => dialog.getByRole('checkbox', { name: 'تدخل العمولة الشهرية الثابتة في أجر الاشتراك' });

  it('is said of every version, begins as on the chosen day, and is sent as it stands on screen', async () => {
    const { sent, user } = company([rate({ id: 'next', effective_from: '2028-01-01', counts_commission: true, needs_verification: false }), rate()]);
    expect(await screen.findByText(COUNTS)).toBeInTheDocument();
    expect(screen.getByText(`لا ${COUNTS}`)).toBeInTheDocument();
    const dialog = await begin(user, '2028-03-01');
    expect(box(dialog)).toBeChecked();
    await user.clear(dialog.getByLabelText(/يسري من/));
    await user.type(dialog.getByLabelText(/يسري من/), '2027-03-01');
    expect(box(dialog)).not.toBeChecked();
    await user.click(save(dialog));
    await screen.findByText(/^حُفظ إصدار/);
    expect(sent[0]).toMatchObject({ effective_from: '2027-03-01', counts_commission: false });
    // Nothing changed for this scheme: nothing is offered for the others.
    expect(screen.queryByRole('button', { name: /^إصدار لنظام/ })).toBeNull();
  });

  it('offers the same choice to each other scheme, with its own figures, one version at a time', async () => {
    const { sent, user } = company(three());
    const dialog = await begin(user, '2027-03-01');
    await user.click(box(dialog));
    await user.click(save(dialog));
    await user.click(await screen.findByRole('button', { name: 'إصدار لنظام «غير سعودي»' }));
    const second = within(await screen.findByRole('dialog'));
    expect(second.getByLabelText(/يسري من/)).toHaveValue('2027-03-01');
    expect(box(second)).toBeChecked();
    await user.click(save(second));
    await waitFor(() => expect(screen.queryByRole('button', { name: 'إصدار لنظام «غير سعودي»' })).toBeNull());
    expect(sent[1]).toMatchObject({ regime: 'NON_SAUDI', effective_from: '2027-03-01', employee_rate_bp: 0, employer_rate_bp: 200, counts_commission: true });
    expect(screen.getByRole('button', { name: 'إصدار لنظام «سعودي (قبل يوليو 2024)»' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'اترك البقية كما هي' }));
    expect(screen.queryByRole('button', { name: /^إصدار لنظام/ })).toBeNull();
    expect(sent).toHaveLength(2);
  });

  it('does not offer a second version of one day, and says why', async () => {
    const [legacy, now, foreign] = three() as [Schemas['GosiRate'], Schemas['GosiRate'], Schemas['GosiRate']];
    const { user } = company([rate({ ...foreign, id: 'd', effective_from: '2027-03-01', needs_verification: false }), legacy, now, foreign]);
    const dialog = await begin(user, '2027-03-01');
    await user.click(box(dialog));
    await user.click(save(dialog));
    expect(await screen.findByText(/^لنظام «غير سعودي» إصدار يبدأ في .*2027 نفسه، ولا تدخل فيه العمولة الثابتة/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'إصدار لنظام «غير سعودي»' })).toBeNull();
    expect(screen.getByRole('button', { name: 'إصدار لنظام «سعودي (قبل يوليو 2024)»' })).toBeInTheDocument();
  });

  it('the figures go with the date until the reader writes one of them', async () => {
    const { user } = company([rate({ id: 'next', effective_from: '2028-01-01', employee_rate_bp: 1100, max_wage: 5_000_000 }), rate()]);
    const dialog = await begin(user, '2028-03-01');
    const [date, share, most] = [dialog.getByLabelText(/يسري من/), dialog.getByRole('textbox', { name: /حصة الموظف/ }), dialog.getByRole('textbox', { name: /أعلى أجر/ })];
    expect(share).toHaveValue('11');
    expect(most).toHaveValue('50000.00');
    await user.clear(share);
    await user.type(share, '12');
    await user.clear(date);
    await user.type(date, '2027-03-01');
    expect(share).toHaveValue('12');
    expect(most).toHaveValue('50000.00');
  });

  it('names the version of the company that ends the choice, before and after saving', async () => {
    const { user } = company([rate({ id: 'next', effective_from: '2028-01-01', needs_verification: false }), rate()]);
    const ends = /^من .*2028 يبدأ إصدار أدخلته منشأتك من قبل، ولا تدخل فيه العمولة الثابتة\.$/;
    const dialog = await begin(user, '2027-03-01');
    expect(dialog.queryByText(ends)).toBeNull();
    await user.click(box(dialog));
    expect(dialog.getByText(ends)).toBeInTheDocument();
    await user.click(save(dialog));
    expect(await screen.findByText(/^حُفظ إصدار.*يبدأ إصدار أدخلته منشأتك من قبل، ولا تدخل فيه/)).toBeInTheDocument();
  });

  it('says that it changes in no locked month, before it is sent and when the server refuses it', async () => {
    const { user } = company([rate()], { locked: ['2027-02'], refuse: () => errorResponse(409, 'CONFLICT', [{ field: 'effective_from', code: 'LOCKED_MONTH' }]) });
    const dialog = await begin(user, '2027-01-01');
    // Other figures may begin before a locked month.
    expect(await dialog.findByText(/^هذا التاريخ يشمل مسيرات مقفلة، آخرها مسير فبراير 2027/)).toBeInTheDocument();
    await user.click(box(dialog));
    expect(dialog.getByText(/^يغيّر هذا الإصدار حساب العمولة في شهور مقفلة، آخرها فبراير 2027/)).toBeInTheDocument();
    await user.click(save(dialog));
    expect(await dialog.findByText(/^لا يتغير حساب العمولة في شهر مقفل/)).toBeInTheDocument();
    await waitFor(() => expect(dialog.getByLabelText(/يسري من/)).toHaveFocus());
    expect(box(dialog)).toBeChecked();
  });

  it('keeps what was typed while a run is being calculated', async () => {
    let busy = true;
    const { user } = company([rate()], { refuse: () => (busy ? errorResponse(409, 'CONFLICT', [{ field: 'month', code: 'PAYROLL_BUSY' }]) : null) });
    const dialog = await begin(user, '2027-03-01');
    await user.click(box(dialog));
    await user.click(save(dialog));
    expect(await dialog.findByText(/لأن مسيرًا يُحسب أو يُراجع أو يُقفل الآن/)).toBeInTheDocument();
    expect(box(dialog)).toBeChecked();
    busy = false;
    await user.click(save(dialog));
    expect(await screen.findByText(/^حُفظ إصدار/)).toBeInTheDocument();
  });

  it('a version that arrived after a lost answer is his only with the same choice', async () => {
    let items = [rate()];
    const { client } = fakeApi({
      'GET /v1/payroll/gosi-rates': () => jsonResponse(200, { items }),
      'GET /v1/payroll/runs': () => jsonResponse(200, { items: [], page: { has_more: false, next_cursor: null } }),
      'POST /v1/payroll/gosi-rates': ({ body }) => {
        // Somebody else entered the same figures, without the commission.
        items = [rate({ ...(body as Schemas['GosiRateInput']), counts_commission: false, id: 'other', needs_verification: false }), ...items];
        return errorResponse(503, 'SERVICE_UNAVAILABLE');
      },
    });
    const { user } = renderScreen(<GosiRatesPage def={sectionDef('PAY_COMPONENTS')!} framed />, { client, permissions: grantedPermissions(MAY) });
    const dialog = await begin(user, '2027-03-01');
    await user.click(box(dialog));
    await user.click(save(dialog));
    expect(await dialog.findByText(/والإصدار غير موجود في القائمة/)).toBeInTheDocument();
  });
});
