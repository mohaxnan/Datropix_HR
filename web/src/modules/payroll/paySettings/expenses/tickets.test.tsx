import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type TicketsMock, createTicketsMock, ticketPolicyHandlers } from '@/mocks/ticketPolicyHandlers';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';
import { checkDraft, parseCost } from './ticketPolicy';

// The annual ticket policy (T-0282), on the last tab of the pay components.

const PAGE = '/admin/settings/pay-components?tab=expenses';
const PEOPLE = ['EGY', 'EGY', 'EGY', 'SAU', 'SAU', 'IND'].map((nationality) => ({ nationality, status: 'ACTIVE' }));
const error = (status: number, code: string, details: Array<{ field: string; code: string }> = []) =>
  HttpResponse.json({ error: { code, message: 'x', request_id: 'r-1', details } }, { status });

function open({ at = `${PAGE}&policy=ticket`, extra = [], locale, people = PEOPLE, prepare }: { at?: string; extra?: RequestHandler[]; locale?: 'en'; people?: typeof PEOPLE; prepare?: (db: TicketsMock) => void } = {}) {
  const db = createTicketsMock();
  prepare?.(db);
  const sent: Array<[path: string, body: unknown]> = [];
  const spy = http.put('*/v1/payroll/*', async ({ request }) => void sent.push([new URL(request.url).pathname.replace('/v1/payroll/ticket-policy', ''), await request.clone().json()]));
  const client = createMockApiClient([spy, ...extra, ...ticketPolicyHandlers(db, () => people)]);
  window.history.replaceState(null, '', at);
  return { db, sent, ...renderScreen(<SettingsRoutePage />, { client, permissions: grantedPermissions(['payroll.run.read']), ...(locale ? { locale } : {}) }) };
}
const saved = (db: TicketsMock) => Object.assign(db.policy, { version: 4, pays: 'YEARLY', includes_family: true, max_family_members: 3 });
const family = () => screen.findByRole('switch', { name: 'إضافة أفراد العائلة' });
const members = () => screen.getByRole('textbox', { name: /أقصى عدد من أفراد العائلة/ });
const pays = () => screen.getByRole('combobox', { name: /تُدفع التذكرة/ });
const save = () => screen.queryByRole('button', { name: 'حفظ' });
const row = (code: string) => within(document.querySelector<HTMLElement>(`[data-nationality="${code}"]`)!);
const pencil = (name: string) => screen.findByRole('button', { name: `تعديل تكلفة تذكرة: ${name}` });
/** The focus on the first wrong field comes with the next frame; typing before it could end in that field. */
const frame = () => new Promise((done) => requestAnimationFrame(done));
const amount = () => screen.getByRole('textbox', { name: /تكلفة التذكرة بالريال/ });

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the last tab', () => {
  it('has two cards, and a policy opens and closes as a page of its own', async () => {
    const { user } = open({ at: PAGE });
    expect(await screen.findByRole('link', { name: 'مصاريف أخرى' })).toHaveAttribute('aria-current', 'page');
    expect(screen.getAllByRole('heading', { level: 2 }).map((heading) => heading.textContent)).toEqual(['تذكرة الطيران', 'رحلة عمل']);
    await user.click(screen.getByRole('link', { name: 'عرض السياسة: تذكرة الطيران' }));
    expect(await screen.findByRole('heading', { name: 'إعدادات التذاكر' })).toBeInTheDocument();
    await user.click(screen.getByRole('link', { name: 'العودة إلى مصاريف أخرى' }));
    expect(await screen.findByRole('link', { name: 'عرض السياسة: تذكرة الطيران' })).toBeInTheDocument();
  });

  it('reads in English', async () => {
    open({ locale: 'en', prepare: (db) => db.amounts.set('IND', 120_000) });
    expect(await screen.findByRole('heading', { name: 'Ticket settings' })).toBeInTheDocument();
    expect(row('EGY').getByText('Egypt')).toBeInTheDocument();
    expect(row('EGY').getByText('Not set')).toBeInTheDocument();
    expect(row('IND').getByText(/1,200\.00/)).toBeInTheDocument();
  });

  it('says when the policy cannot be read, and reads it again', async () => {
    let fail = true;
    const { user } = open({ extra: [http.get('*/v1/payroll/ticket-policy', () => (fail ? error(500, 'INTERNAL') : undefined))] });
    const again = await screen.findByRole('button', { name: /المحاولة/ });
    fail = false;
    await user.click(again);
    expect(await family()).toBeInTheDocument();
  });
});

describe('the policy', () => {
  it('can be saved or cancelled only after a change', async () => {
    const { sent, user } = open({ prepare: saved });
    await family();
    expect(save()).toBeNull();
    await user.clear(members());
    await user.type(members(), '5');
    expect(save()).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'إلغاء' }));
    expect(members()).toHaveValue('3');
    expect(save()).toBeNull();
    expect(sent).toEqual([]);
    await user.clear(members());
    await user.type(members(), '٣');
    expect(save()).toBeNull();
  });

  it('only a ticket by the contract says that nobody can ask for one, in the form and to who only reads', async () => {
    const CLOSED = /لا يستطيع أحد طلب تذكرة/;
    const first = open({ prepare: saved });
    await family();
    expect(screen.queryByText(CLOSED)).toBeNull();
    await first.user.selectOptions(pays(), 'بناء على العقد');
    expect(screen.getByText(CLOSED)).toBeInTheDocument();
    first.unmount();
    open({ prepare: (db) => void Object.assign(db.policy, { pays: 'BY_CONTRACT', may_change: false }) });
    expect(await screen.findByText(CLOSED)).toBeInTheDocument();
  });

  it('asks for the time and for 1 to 10 members, by keyboard too', async () => {
    const { sent, user } = open();
    (await family()).focus();
    await user.keyboard(' ');
    await user.click(save()!);
    await waitFor(() => expect(members()).toHaveFocus());
    expect(pays()).toHaveAccessibleDescription(/الحقل مطلوب/);
    await user.type(members(), '11{Enter}');
    expect(members()).toHaveAccessibleDescription(/لا يزيد العدد على 10/);
    await frame();
    expect(members()).toHaveFocus();
    await user.clear(members());
    await user.type(members(), '10');
    await user.selectOptions(pays(), 'بناء على العقد');
    expect(sent).toEqual([]);
    await user.click(save()!);
    expect(await screen.findByText('حُفظت إعدادات التذاكر.')).toBeInTheDocument();
    expect(sent).toEqual([['', { pays: 'BY_CONTRACT', includes_family: true, max_family_members: 10, expected_version: 0 }]]);
    expect(save()).toBeNull();
  });

  it('without family sends 0 members', async () => {
    const { db, sent, user } = open({ prepare: saved });
    await user.click(await family());
    expect(screen.queryByRole('textbox', { name: /أقصى عدد/ })).toBeNull();
    await user.click(save()!);
    await waitFor(() => expect(db.policy.max_family_members).toBe(0));
    expect(sent[0]![1]).toMatchObject({ includes_family: false, max_family_members: 0 });
  });

  it('changed by somebody else: his value is shown and the other typed one stays', async () => {
    const { db, user } = open({ prepare: saved });
    await family();
    await user.selectOptions(pays(), 'بناء على العقد');
    Object.assign(db.policy, { version: 5, max_family_members: 8 });
    await user.click(save()!);
    expect(await screen.findByText(/غيّر شخص آخر هذه القيم قبلك: أقصى عدد من أفراد العائلة/)).toBeInTheDocument();
    expect(members()).toHaveValue('8');
    expect(pays()).toHaveValue('BY_CONTRACT');
    await user.click(save()!);
    await waitFor(() => expect(db.policy).toMatchObject({ pays: 'BY_CONTRACT', max_family_members: 8 }));
  });

  it('is saved although somebody else wrote a cost meanwhile', async () => {
    const { db, sent, user } = open({ prepare: saved });
    await family();
    await user.selectOptions(pays(), 'بناء على العقد');
    db.policy.version = 5;
    db.amounts.set('IND', 5);
    await user.click(save()!);
    expect(await screen.findByText('حُفظت إعدادات التذاكر.')).toBeInTheDocument();
    expect(sent.map(([, body]) => (body as { expected_version: number }).expected_version)).toEqual([4, 5]);
  });

  it('without an answer: not saved is said so, and saved is found out', async () => {
    let lose: 'before' | 'after' | null = 'before';
    const lost = http.put('*/v1/payroll/ticket-policy', () => {
      if (!lose) return undefined;
      if (lose === 'after') Object.assign(api.db.policy, { pays: 'BY_CONTRACT', version: 5 });
      lose = lose === 'before' ? 'after' : null;
      return error(503, 'SERVICE_UNAVAILABLE');
    });
    const api = open({ extra: [lost], prepare: saved });
    await family();
    await api.user.selectOptions(pays(), 'بناء على العقد');
    await api.user.click(save()!);
    expect(await screen.findByText(/والقيمة القديمة هي المحفوظة/)).toBeInTheDocument();
    await api.user.click(save()!);
    expect(await screen.findByText('حُفظت إعدادات التذاكر.')).toBeInTheDocument();
  });

  it('is asked about before something typed is lost', async () => {
    const { user } = open({ prepare: saved });
    await user.click(await family());
    await user.click(screen.getByRole('link', { name: 'العودة إلى مصاريف أخرى' }));
    const question = within(await screen.findByRole('dialog'));
    expect(question.getByText(/يضيع ما كتبته في سياسة التذاكر/)).toBeInTheDocument();
    await user.click(question.getAllByRole('button', { name: 'ابقَ في الصفحة' }).at(-1)!);
    expect(await family()).not.toBeChecked();
  });

  it('is read only for who may not change it', async () => {
    open({ prepare: (db) => Object.assign(saved(db), { may_change: false }) });
    expect(await screen.findByText(/يغيّر هذه السياسة من له صلاحية/)).toBeInTheDocument();
    expect(screen.getByText('سنويًا')).toBeInTheDocument();
    expect(screen.queryByRole('checkbox')).toBeNull();
    expect(screen.queryByRole('button', { name: /تعديل تكلفة/ })).toBeNull();
  });
});

describe('the costs', () => {
  it('show the people of each nationality; an empty one is empty and 0 is 0', async () => {
    open({ prepare: (db) => db.amounts.set('SAU', 0).set('PHL', 90_050) });
    await pencil('مصر');
    expect([...document.querySelectorAll('[data-nationality]')].map((one) => one.getAttribute('data-nationality'))).toEqual(['EGY', 'SAU', 'IND', 'PHL']);
    expect(row('EGY').getByText('عدد الموظفين: 3')).toBeInTheDocument();
    expect(row('EGY').getByText('لم تُحدَّد')).toBeInTheDocument();
    expect(row('EGY').queryByText(/0\.00/)).toBeNull();
    expect(row('SAU').getByText(/0\.00/)).toBeInTheDocument();
    expect(row('PHL').getByText('لا موظف نشطًا الآن')).toBeInTheDocument();
  });

  it('one is changed in its row, by keyboard, and stays after a reload', async () => {
    const { db, sent, unmount, user } = open();
    (await pencil('مصر')).focus();
    await user.keyboard('{Enter}');
    await waitFor(() => expect(amount()).toHaveFocus());
    expect(amount()).toHaveValue('');
    expect(screen.getByRole('button', { name: 'تعديل تكلفة تذكرة: الهند' })).toBeDisabled();
    await user.keyboard('abc{Enter}');
    expect(amount()).toHaveAccessibleDescription(/اكتب مبلغًا بالريال/);
    await user.clear(amount());
    await user.keyboard('1,500.50{Enter}');
    expect(await screen.findByText('حُفظت تكلفة التذكرة: مصر.')).toBeInTheDocument();
    expect(sent).toEqual([['/costs/EGY', { amount: 150_050, expected_version: 0 }]]);
    await waitFor(async () => expect(await pencil('مصر')).toHaveFocus());
    expect(row('EGY').getByText(/1,500\.50/)).toBeInTheDocument();
    unmount();
    open({ prepare: (fresh) => Object.assign(fresh, db) });
    await pencil('مصر');
    expect(row('EGY').getByText(/1,500\.50/)).toBeInTheDocument();
  });

  it('a cost is taken away by emptying the field, and an empty one saved empty changes nothing', async () => {
    const { db, sent, user } = open({ prepare: (before) => before.amounts.set('EGY', 100) });
    await user.click(await pencil('مصر'));
    expect(amount()).toHaveAccessibleDescription('اترك الحقل فارغًا واحفظ لإزالة التكلفة.');
    await user.clear(amount());
    await user.keyboard('{Enter}');
    expect(await screen.findByText(/^أُزيلت تكلفة التذكرة: مصر\./)).toBeInTheDocument();
    expect(sent).toEqual([['/costs/EGY', { amount: null, expected_version: 0 }]]);
    expect(db.amounts.has('EGY')).toBe(false);
    expect(row('EGY').getByText('لم تُحدَّد')).toBeInTheDocument();
    await user.click(await pencil('مصر'));
    await user.keyboard('{Enter}');
    expect(screen.queryByRole('textbox', { name: /تكلفة التذكرة بالريال/ })).toBeNull();
    expect(sent).toHaveLength(1);
  });

  it('Escape leaves the row as it was', async () => {
    const { sent, user } = open({ prepare: (db) => db.amounts.set('EGY', 100) });
    await user.click(await pencil('مصر'));
    await user.type(amount(), '9{Escape}');
    expect(row('EGY').getByText(/1\.00/)).toBeInTheDocument();
    expect(sent).toEqual([]);
  });

  it('the same cost changed by somebody else is not written over without a word', async () => {
    const { db, user } = open({ prepare: (before) => before.amounts.set('EGY', 100) });
    await user.click(await pencil('مصر'));
    await user.clear(amount());
    await user.type(amount(), '5');
    db.amounts.set('EGY', 700);
    db.policy.version = 1;
    await user.keyboard('{Enter}');
    expect(await screen.findByText(/وقيمته الآن: 7\.00/)).toBeInTheDocument();
    expect(amount()).toHaveValue('5');
    expect(db.amounts.get('EGY')).toBe(700);
    await user.click(amount());
    await user.keyboard('{Enter}');
    await waitFor(() => expect(db.amounts.get('EGY')).toBe(500));
  });

  it('are searched in both languages', async () => {
    const { user } = open();
    await pencil('مصر');
    const search = screen.getByRole('searchbox', { name: 'ابحث عن جنسية' });
    await user.type(search, 'india');
    expect(document.querySelectorAll('[data-nationality]')).toHaveLength(1);
    await user.clear(search);
    await user.type(search, 'زززز');
    expect(screen.getByText('لا نتيجة تطابق البحث.')).toBeInTheDocument();
  });

  it('a company without employees has no data', async () => {
    open({ people: [] });
    expect(await screen.findByText(/^لا توجد بيانات/)).toBeInTheDocument();
  });
});

describe('both cards typed in', () => {
  const inForm = (name: string) => within(screen.getByRole('switch', { name: 'إضافة أفراد العائلة' }).closest('form')!).getByRole('button', { name });
  const both = async (prepare: (db: TicketsMock) => void = saved) => {
    const api = open({ prepare });
    await family();
    await api.user.clear(members());
    await api.user.type(members(), '5');
    await api.user.click(await pencil('مصر'));
    await api.user.clear(amount());
    await api.user.type(amount(), '9');
    return api;
  };

  it('a cost saved first does not hide what somebody else changed in the policy', async () => {
    const { db, sent, user } = await both();
    Object.assign(db.policy, { version: 5, pays: 'BY_CONTRACT' });
    await user.type(amount(), '{Enter}');
    expect(await screen.findByText('حُفظت تكلفة التذكرة: مصر.')).toBeInTheDocument();
    await frame();
    sent.length = 0;
    await user.click(inForm('حفظ'));
    expect(await screen.findByText(/غيّر شخص آخر هذه القيم قبلك: تُدفع التذكرة/)).toBeInTheDocument();
    expect(sent).toEqual([]);
    expect(db.policy.pays).toBe('BY_CONTRACT');
    expect(pays()).toHaveValue('BY_CONTRACT');
    expect(members()).toHaveValue('5');
    await user.click(inForm('حفظ'));
    await waitFor(() => expect(db.policy).toMatchObject({ pays: 'BY_CONTRACT', max_family_members: 5 }));
  });

  it('a policy saved first does not hide the same cost changed by somebody else', async () => {
    const { db, user } = await both((before) => saved(before) && before.amounts.set('EGY', 100));
    db.amounts.set('EGY', 700);
    db.policy.version = 5;
    await user.click(inForm('حفظ'));
    expect(await screen.findByText('حُفظت إعدادات التذاكر.')).toBeInTheDocument();
    await frame();
    await user.type(amount(), '{Enter}');
    expect(await screen.findByText(/وقيمته الآن: 7\.00/)).toBeInTheDocument();
    expect(db.amounts.get('EGY')).toBe(700);
    expect(amount()).toHaveValue('9');
    await user.type(amount(), '{Enter}');
    await waitFor(() => expect(db.amounts.get('EGY')).toBe(900));
  });

  it('a form put back to its old values follows the newest policy', async () => {
    const { db, user } = await both();
    await user.clear(members());
    await user.type(members(), '3');
    Object.assign(db.policy, { version: 5, max_family_members: 8 });
    await user.type(amount(), '{Enter}');
    await waitFor(() => expect(members()).toHaveValue('8'));
  });
});

describe('what is typed', () => {
  it('a cost may be 0, with Arabic digits, and not more than the limit', () => {
    expect([parseCost('0'), parseCost('١٢٠٠٫٥'), parseCost('10000000'), parseCost('10000000.01'), parseCost('-1'), parseCost('1.234'), parseCost('')]).toEqual([0, 120_050, 1_000_000_000, null, null, null, null]);
  });
  it('members are a whole number from 1 to 10', () => {
    const check = (typed: string) => checkDraft({ pays: 'YEARLY', family: true, members: typed }).members;
    expect(['', '0', '1', '10', '11', '2.5', 'x'].map(check)).toEqual(['required', 'membersRange', undefined, undefined, 'membersTooMany', 'membersRange', 'membersRange']);
    expect(checkDraft({ pays: 'YEARLY', family: false, members: '99' })).toEqual({});
  });
});
