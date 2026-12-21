import { addDays } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { CARD_KEYS } from '../listModel';
import { type PeopleDb, card, cardNumber, codes, openList, recorder } from './listTestKit';

// T-0243 W1: count cards, states, new filters, chips, sort, paging (mock API in the contract's shapes).
vi.setConfig({ testTimeout: 60_000 });

const COUNTS = '*/v1/people/employees/counts';
const LIST = '*/v1/people/employees';
const CARD_NAMES = ['الكل', 'على رأس العمل', 'انضموا حديثًا', 'في فترة التجربة', 'في فترة الإشعار', 'انتهت خدمتهم', 'وثائق تنتهي قريبًا', 'لم يدخلوا النظام أبدًا'];

/** One person joined five days ago (new, on probation), one leaves next week (notice). */
function seedStates(db: PeopleDb) {
  const joined = db.employees[3]!;
  joined.hire_date = addDays(db.today, -5);
  db.contracts.get(joined.id)![0]!.probation_end_date = addDays(db.today, 84);
  db.employees[4]!.end_date = addDays(db.today, 7);
}

beforeEach(() => {
  window.history.replaceState(null, '', '/people/employees');
  window.localStorage.clear();
});

describe('count cards', () => {
  it('each card number equals the people listed after pressing it, with and without another filter', async () => {
    const { user } = await openList({ prepare: seedStates });
    await screen.findByRole('group', { name: 'عدد الموظفين حسب الوضع' });
    for (const withEntity of [false, true]) {
      if (withEntity) await user.selectOptions(screen.getByLabelText('الكيان النظامي'), screen.getAllByRole('option', { name: 'شركة المثال للتجارة' })[0]!);
      for (const name of CARD_NAMES) {
        await user.click(card(name));
        await waitFor(() => expect(card(name)).toHaveAttribute('aria-pressed', 'true'));
        const expected = cardNumber(name);
        if (expected === 0) await screen.findByText('لا نتائج مطابقة');
        else await waitFor(() => expect(codes()).toHaveLength(expected));
      }
    }
  });

  it('one card at a time; the counts request never carries the pressed card', async () => {
    const asked = recorder();
    const { user } = await openList({ prepare: seedStates, extra: asked.handlers });
    await screen.findByRole('group', { name: 'عدد الموظفين حسب الوضع' });
    expect(card('الكل')).toHaveAttribute('aria-pressed', 'true');
    await user.click(card('انضموا حديثًا'));
    await waitFor(() => expect(codes()).toEqual(['E1004']));
    expect(window.location.search).toBe('?employment_state=NEW');
    await user.click(card('انتهت خدمتهم'));
    await waitFor(() => expect(codes()).toEqual(['E1006', 'E1012']));
    expect(CARD_NAMES.filter((name) => card(name).getAttribute('aria-pressed') === 'true')).toEqual(['انتهت خدمتهم']);
    await user.click(card('انتهت خدمتهم'));
    await waitFor(() => expect(card('الكل')).toHaveAttribute('aria-pressed', 'true'));
    for (const query of asked.counts) for (const key of CARD_KEYS) expect(query.has(key)).toBe(false);
    // The select of the main row is the same control (D1).
    expect(screen.getByLabelText('الوضع الوظيفي')).toHaveValue('');
    await user.selectOptions(screen.getByLabelText('الوضع الوظيفي'), 'PROBATION');
    await waitFor(() => expect(card('في فترة التجربة')).toHaveAttribute('aria-pressed', 'true'));
  });

  it('D3: documents and never-signed-in ask for the people at work only', async () => {
    const asked = recorder();
    const { user } = await openList({ extra: asked.handlers });
    await screen.findByRole('group', { name: 'عدد الموظفين حسب الوضع' });
    await user.click(card('وثائق تنتهي قريبًا'));
    await waitFor(() => expect(asked.lists.at(-1)!.toString()).toBe('employment_state=ACTIVE&document_expiry=EXPIRED_OR_EXPIRING&limit=25'));
    await user.click(card('لم يدخلوا النظام أبدًا'));
    await waitFor(() => expect(asked.lists.at(-1)!.toString()).toBe('employment_state=ACTIVE&user_account=NONE&limit=25'));
    expect(codes()).toEqual(['E1008']);
  });

  it('a card that finds nobody says so in its own words', async () => {
    const { user } = await openList();
    await screen.findByRole('group', { name: 'عدد الموظفين حسب الوضع' });
    await user.click(card('في فترة الإشعار'));
    expect(await screen.findByText('لا أحد في فترة الإشعار ضمن التصفية الحالية.')).toBeInTheDocument();
  });

  it('counts failing leaves the list usable; a limited reader is told, a company-wide one is not', async () => {
    const failing = await openList({ extra: [http.get(COUNTS, () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null } }, { status: 500 }))] });
    expect(await screen.findByText('تعذّر حساب الأعداد.')).toBeInTheDocument();
    expect(codes()).toHaveLength(12);
    expect(screen.queryByText('الأعداد والأسماء هنا لمن تملك صلاحية رؤيتهم فقط.')).toBeNull();
    failing.unmount();
    await openList({ prepare: (db) => (db.list.limited = true) });
    expect(await screen.findByText('الأعداد والأسماء هنا لمن تملك صلاحية رؤيتهم فقط.')).toBeInTheDocument();
  });

  it('reads in English left to right', async () => {
    await openList({ locale: 'en' });
    await screen.findByRole('group', { name: 'Employees by situation' });
    expect(screen.getByRole('button', { name: 'All, 12' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: 'Sort by Start date' })).toBeInTheDocument();
    expect(document.documentElement).toHaveAttribute('dir', 'ltr');
  });
});

describe('new filters and chips', () => {
  it('every new filter is in the address and survives a reload', async () => {
    const { user, unmount } = await openList();
    await user.click(screen.getByRole('button', { name: 'تصفية أخرى' }));
    await user.selectOptions(screen.getByLabelText('بيانات الدفع'), 'MISSING');
    await waitFor(() => expect(codes()).toEqual(['E1005', 'E1010']));
    await user.selectOptions(screen.getByLabelText('حساب المستخدم'), 'LINKED');
    await user.selectOptions(screen.getByLabelText('الوثائق'), 'EXPIRED');
    await user.selectOptions(screen.getByLabelText('أي وثيقة'), 'ID');
    await waitFor(() => expect(window.location.search).toBe('?document_expiry=EXPIRED&expiry_document=ID&payment_details=MISSING&user_account=LINKED'));
    await user.clear(screen.getByLabelText('خلال (يوم)'));
    await user.type(screen.getByLabelText('خلال (يوم)'), '400');
    expect(screen.getByText('اكتب عددًا من 1 إلى 365.')).toBeInTheDocument();
    // Only a valid window is asked for: the last one typed on the way (40), never 400.
    expect(window.location.search).toContain('expiry_within_days=40&');
    unmount();
    await openList({ waitFor: 'none' });
    expect((await screen.findAllByText(/لا نتائج مطابقة|E10/)).length).toBeGreaterThan(0);
    expect(screen.getByRole('button', { name: 'تصفية أخرى (3)' })).toBeInTheDocument();
  });

  it('removes one chip at a time and moves the focus on', async () => {
    window.history.replaceState(null, '', '/people/employees?employment_state=TERMINATED&nationality=EGY');
    const { user } = await openList();
    const chips = screen.getByRole('list', { name: 'التصفية الحالية' });
    expect(within(chips).getAllByRole('button').map((button) => button.getAttribute('aria-label'))).toEqual([
      'إزالة تصفية «انتهت خدمتهم»',
      'إزالة تصفية «الجنسية»',
    ]);
    await user.click(within(chips).getByRole('button', { name: 'إزالة تصفية «انتهت خدمتهم»' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'إزالة تصفية «الجنسية»' })).toHaveFocus());
    await waitFor(() => expect(codes()).toEqual(['E1003', 'E1006', 'E1009', 'E1012']));
    await user.click(screen.getByRole('button', { name: 'إزالة تصفية «الجنسية»' }));
    await waitFor(() => expect(screen.getByRole('searchbox', { name: 'بحث' })).toHaveFocus());
    expect(window.location.search).toBe('');
  });

  it('old file-status links still work and show under «حالة الملف»', async () => {
    window.history.replaceState(null, '', '/people/employees?status=INACTIVE');
    await openList();
    expect(codes()).toEqual(['E1006', 'E1012']);
    expect(screen.getByLabelText('حالة الملف')).toHaveValue('INACTIVE');
  });

  it('hides the group filter from who may not list groups; a deleted group says so and can be removed', async () => {
    const { user, unmount } = await openList({ prepare: (db) => (db.groups.companyRead = false) });
    await user.click(screen.getByRole('button', { name: 'تصفية أخرى' }));
    expect(screen.queryByLabelText('المجموعة')).toBeNull();
    unmount();
    window.history.replaceState(null, '', '/people/employees?group_id=0f700000-0000-4000-8000-000000000999');
    const again = await openList({ waitFor: 'none' });
    expect(await screen.findByText('المجموعة المختارة في التصفية لم تعد موجودة.')).toBeInTheDocument();
    await again.user.click(screen.getByRole('button', { name: 'إزالة تصفية المجموعة' }));
    await screen.findByRole('table');
    expect(codes()).toHaveLength(12);
  });
});

describe('sort and paging', () => {
  it('cycles a header: ascending, descending, default; announces it and starts at page 1', async () => {
    const asked = recorder();
    const { user } = await openList({ count: 30, extra: asked.handlers });
    await user.click(screen.getByRole('button', { name: 'التالي' }));
    await waitFor(() => expect(asked.lists.at(-1)!.get('cursor')).toBe('25'));
    const header = () => screen.getByRole('button', { name: 'فرز حسب تاريخ المباشرة' }).closest('th')!;
    await user.click(screen.getByRole('button', { name: 'فرز حسب تاريخ المباشرة' }));
    await waitFor(() => expect(header()).toHaveAttribute('aria-sort', 'ascending'));
    expect(asked.lists.at(-1)!.get('cursor')).toBeNull();
    expect(screen.getAllByText(/مرتبة حسب تاريخ المباشرة، تصاعديًا/).length).toBeGreaterThan(0);
    await user.click(screen.getByRole('button', { name: 'فرز حسب تاريخ المباشرة' }));
    await waitFor(() => expect(header()).toHaveAttribute('aria-sort', 'descending'));
    await waitFor(() => expect(codes()[0]).toBe('E1030'));
    expect(window.location.search).toBe('?sort=HIRE_DATE&descending=true');
    await user.click(screen.getByRole('button', { name: 'فرز حسب تاريخ المباشرة' }));
    await waitFor(() => expect(header()).not.toHaveAttribute('aria-sort'));
    expect(screen.getByRole('button', { name: 'فرز حسب الرقم الوظيفي' }).closest('th')).toHaveAttribute('aria-sort', 'ascending');
    expect(window.location.search).toBe('');
    // The name column sorts by the name of the language.
    await user.click(screen.getByRole('button', { name: 'فرز حسب الموظف' }));
    await waitFor(() => expect(asked.lists.at(-1)!.get('sort')).toBe('NAME_AR'));
  });

  it('a stale cursor and an old sort recover without a word', async () => {
    let refuse = { cursor: true, sort: true };
    const bad = (field: string) => HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field, code: 'INVALID_VALUE' }] } }, { status: 400 });
    const { user } = await openList({
      count: 30,
      extra: [
        http.get(LIST, ({ request }) => {
          const query = new URL(request.url).searchParams;
          if (refuse.cursor && query.get('cursor')) return (refuse = { ...refuse, cursor: false }), bad('cursor');
          if (refuse.sort && query.get('sort')) return (refuse = { ...refuse, sort: false }), bad('sort');
          return undefined;
        }),
      ],
    });
    await user.click(screen.getByRole('button', { name: 'التالي' }));
    await waitFor(() => expect(screen.getByText('الصفحة 1')).toBeInTheDocument());
    await user.click(screen.getByRole('button', { name: 'فرز حسب تاريخ المباشرة' }));
    await waitFor(() => expect(window.location.search).toBe(''));
    await screen.findByRole('table');
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('says "1–25 of N" from the counts and remembers the page size', async () => {
    const { user, unmount } = await openList({ count: 30 });
    expect(await screen.findByText('من 1 إلى 25 من أصل 30')).toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText('عدد الصفوف في الصفحة'), '50');
    expect(await screen.findByText('من 1 إلى 30 من أصل 30')).toBeInTheDocument();
    unmount();
    await openList({ count: 30 });
    expect(screen.getByLabelText('عدد الصفوف في الصفحة')).toHaveValue('50');
  });
});
