import { screen, waitFor, within } from '@testing-library/react';
import { http } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { type PeopleDb, codes, heads, openList } from './listTestKit';
import { viewKey } from './viewModel';

// T-0243 W3: saved views — save, apply, change, rename, share, delete, and every refusal.
vi.setConfig({ testTimeout: 60_000 });

const VIEW_ID = (n: number) => `0f800000-0000-4000-8000-${String(900 + n).padStart(12, '0')}`;

function seedView(db: PeopleDb, n: number, part: Partial<PeopleDb['list']['views'][number]> = {}) {
  db.list.views.push({
    id: VIEW_ID(n),
    owner: 'me',
    mine: true,
    name: `عرض ${n}`,
    shared: false,
    columns: ['EMPLOYEE_CODE', 'NATIONALITY'],
    filters: { nationality: 'EGY' },
    sort: { column: 'HIRE_DATE', descending: true },
    version: 1,
    updated_at: '2026-12-01T09:00:00Z',
    ...part,
  });
}

async function menu(user: Awaited<ReturnType<typeof openList>>['user'], trigger: RegExp = /العروض المحفوظة|العرض: /) {
  await waitFor(() => expect(screen.getByRole('button', { name: trigger })).toBeEnabled());
  await user.click(screen.getByRole('button', { name: trigger }));
  return screen.findByRole('menu');
}

beforeEach(() => {
  window.history.replaceState(null, '', '/people/employees');
  window.localStorage.clear();
});

describe('saved views', () => {
  it('saves the screen as a view without the search, then changes, renames, shares and deletes it', async () => {
    const bodies: unknown[] = [];
    const versions: string[] = [];
    const spy = [
      http.post('*/v1/people/employee-views', async ({ request }) => {
        bodies.push(await request.clone().json());
      }),
      http.put('*/v1/people/employee-views/:id', async ({ request }) => {
        bodies.push(await request.clone().json());
        versions.push(new URL(request.url).searchParams.get('expected_version')!);
      }),
      http.delete('*/v1/people/employee-views/:id', ({ request }) => {
        versions.push(new URL(request.url).searchParams.get('expected_version')!);
      }),
    ];
    const { user, db } = await openList({ extra: spy });
    await user.type(screen.getByRole('searchbox', { name: 'بحث' }), '1100000000{Enter}');
    await waitFor(() => expect(codes()).toEqual(['E1001']));
    await user.selectOptions(screen.getByLabelText('الوضع الوظيفي'), 'ACTIVE');

    await user.click(within(await menu(user)).getByRole('menuitem', { name: 'حفظ كعرض جديد…' }));
    const dialog = await screen.findByRole('dialog', { name: 'حفظ كعرض جديد' });
    expect(within(dialog).getByLabelText(/اسم العرض/)).toHaveFocus();
    await user.type(within(dialog).getByLabelText(/اسم العرض/), 'على رأس العمل');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ العرض' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'العرض: «على رأس العمل»' })).toBeInTheDocument());
    expect(screen.getByText('حُفظ العرض.')).toBeInTheDocument();
    expect(JSON.stringify(bodies)).not.toContain('1100000000');
    expect(bodies[0]).toMatchObject({ name: 'على رأس العمل', shared: false, filters: { employment_state: 'ACTIVE' }, sort: null });
    expect(new URLSearchParams(window.location.search).get('view')).toBe(db.list.views[0]!.id);
    expect(window.localStorage.getItem(viewKey(undefined))).toBe(db.list.views[0]!.id);

    // Changed → "(معدَّل)" → save the changes with the version seen.
    await user.click(screen.getByRole('button', { name: 'فرز حسب تاريخ المباشرة' }));
    const changed = await menu(user, /\(معدَّل\)/);
    await user.click(within(changed).getByRole('menuitem', { name: 'حفظ التعديلات على «على رأس العمل»' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'العرض: «على رأس العمل»' })).toBeInTheDocument());
    expect(bodies[1]).toMatchObject({ sort: { column: 'HIRE_DATE', descending: false } });

    await user.click(within(await menu(user)).getByRole('menuitem', { name: 'إعادة تسمية «على رأس العمل»…' }));
    const rename = await screen.findByRole('dialog');
    await user.clear(within(rename).getByLabelText(/اسم العرض/));
    await user.type(within(rename).getByLabelText(/اسم العرض/), 'الحاضرون');
    await user.click(within(rename).getByRole('button', { name: 'حفظ الاسم' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'العرض: «الحاضرون»' })).toBeInTheDocument());

    await user.click(within(await menu(user)).getByRole('menuitem', { name: 'مشاركة مع الشركة' }));
    await waitFor(() => expect(db.list.views[0]!.shared).toBe(true));
    await user.click(within(await menu(user)).getByRole('menuitem', { name: 'إيقاف المشاركة' }));
    await waitFor(() => expect(db.list.views[0]!.shared).toBe(false));

    await user.click(within(await menu(user)).getByRole('menuitem', { name: 'حذف «الحاضرون»…' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'حذف العرض' }));
    await waitFor(() => expect(screen.getByText('حُذف العرض.')).toBeInTheDocument());
    expect(db.list.views).toHaveLength(0);
    expect(versions).toEqual(['1', '2', '3', '4', '5']);
    expect(screen.getByRole('button', { name: 'العروض المحفوظة' })).toHaveFocus();
  });

  it('applies a view: columns, filters and order come back, the search is cleared, paging restarts', async () => {
    const { user } = await openList({ prepare: (db) => seedView(db, 1) });
    await user.type(screen.getByRole('searchbox', { name: 'بحث' }), 'E10{Enter}');
    const list = await menu(user);
    expect(within(list).getByRole('menuitemradio', { name: 'العرض الافتراضي' })).toHaveAttribute('aria-checked', 'true');
    await user.click(within(list).getByRole('menuitemradio', { name: 'عرض 1' }));
    await waitFor(() => expect(heads()).toEqual(['الموظف', 'الرقم الوظيفي', 'الجنسية']));
    await waitFor(() => expect(codes()).toEqual(['E1012', 'E1009', 'E1006', 'E1003']));
    expect(screen.getByRole('searchbox', { name: 'بحث' })).toHaveValue('');
    expect(window.location.search).toBe(`?view=${VIEW_ID(1)}&nationality=EGY&sort=HIRE_DATE&descending=true`);
    expect(screen.getAllByText('العرض: «عرض 1»').length).toBeGreaterThan(0);
  });

  it('another person’s shared view applies but offers only "save as new"; changing it meanwhile is refused', async () => {
    const { user, db } = await openList({ prepare: (db) => seedView(db, 2, { owner: 'other', shared: true, mine: false }) });
    const list = await menu(user);
    expect(within(list).getByText('عروض مشتركة مع الشركة')).toBeInTheDocument();
    await user.click(within(list).getByRole('menuitemradio', { name: 'عرض 2' }));
    const again = await menu(user);
    expect(within(again).getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['حفظ كعرض جديد…']);
    await user.keyboard('{Escape}');
    expect(db.list.views).toHaveLength(1);
  });

  it('shows each refusal: duplicate name, 50 views, sharing refused, stale version, not yours, gone', async () => {
    const { user, db, unmount } = await openList({
      prepare: (db) => {
        seedView(db, 1);
        db.list.companyWrite = false;
      },
    });
    const save = async (name: string, share = false) => {
      await user.click(within(await menu(user)).getByRole('menuitem', { name: 'حفظ كعرض جديد…' }));
      const dialog = await screen.findByRole('dialog');
      await user.type(within(dialog).getByLabelText(/اسم العرض/), name);
      if (share) await user.click(within(dialog).getByRole('checkbox', { name: 'مشاركته مع كل من يرى قائمة الموظفين' }));
      await user.click(within(dialog).getByRole('button', { name: 'حفظ العرض' }));
      return dialog;
    };
    let dialog = await save('عرض 1');
    expect(await within(dialog).findByText('لديك عرض بهذا الاسم. اختر اسمًا آخر.')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'إلغاء' }));

    dialog = await save('مشترك', true);
    expect(await within(dialog).findByText(/المشاركة مع الشركة تحتاج صلاحية/)).toBeInTheDocument();
    expect(within(dialog).getByRole('checkbox', { name: 'مشاركته مع كل من يرى قائمة الموظفين' })).not.toBeChecked();
    await user.click(within(dialog).getByRole('button', { name: 'حفظ لي فقط' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'العرض: «مشترك»' })).toBeInTheDocument());

    for (let n = 3; db.list.views.filter((view) => view.owner === 'me').length < 50; n += 1) seedView(db, n);
    dialog = await save('الحادي والخمسون');
    expect(await within(dialog).findByText(/وصلت إلى 50 عرضًا/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'إلغاء' }));

    // Someone changed the applied view in another window.
    db.list.views.find((view) => view.name === 'مشترك')!.version = 7;
    await user.click(screen.getByRole('button', { name: 'فرز حسب تاريخ المباشرة' }));
    await user.click(within(await menu(user, /\(معدَّل\)/)).getByRole('menuitem', { name: 'حفظ التعديلات على «مشترك»' }));
    expect(await screen.findByText(/تغيّر هذا العرض بعد أن فتحته/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'إعادة تحميل العروض' }));

    // Meanwhile it became someone else's shared view: the change is refused, a copy is offered.
    await waitFor(() => expect(screen.queryByText(/تغيّر هذا العرض بعد أن فتحته/)).toBeNull());
    Object.assign(db.list.views.find((view) => view.name === 'مشترك')!, { owner: 'other', shared: true });
    await user.click(within(await menu(user, /\(معدَّل\)/)).getByRole('menuitem', { name: 'حفظ التعديلات على «مشترك»' }));
    expect(await screen.findByText(/هذا العرض مشترك من شخص آخر/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'حفظ كعرض جديد…' }));
    expect(await screen.findByRole('dialog', { name: 'حفظ كعرض جديد' })).toBeInTheDocument();
    await user.keyboard('{Escape}');
    unmount();

    window.history.replaceState(null, '', `/people/employees?view=${VIEW_ID(99)}&nationality=EGY`);
    await openList();
    expect(await screen.findByText('لم يعد هذا العرض موجودًا. تظهر القائمة بالتصفية الحالية.')).toBeInTheDocument();
    await waitFor(() => expect(window.location.search).toBe('?nationality=EGY'));
    expect(codes()).toHaveLength(4);
  });

  it('offers sharing only to a writer who sees the whole company (q595-1)', async () => {
    const { user } = await openList({
      prepare: (db) => {
        seedView(db, 1);
        db.list.limited = true;
      },
    });
    await user.click(within(await menu(user)).getByRole('menuitemradio', { name: 'عرض 1' }));
    const list = await menu(user);
    expect(within(list).getByRole('menuitem', { name: 'إعادة تسمية «عرض 1»…' })).toBeInTheDocument();
    expect(within(list).queryByRole('menuitem', { name: 'مشاركة مع الشركة' })).toBeNull();
    await user.click(within(list).getByRole('menuitem', { name: 'حفظ كعرض جديد…' }));
    expect(within(await screen.findByRole('dialog')).queryByRole('checkbox')).toBeNull();
  });

  it('opens on the view applied last time (D7)', async () => {
    window.localStorage.setItem(viewKey(undefined), VIEW_ID(1));
    await openList({ prepare: (db) => seedView(db, 1) });
    await waitFor(() => expect(heads()).toEqual(['الموظف', 'الرقم الوظيفي', 'الجنسية']));
    expect(window.location.search).toContain(`view=${VIEW_ID(1)}`);
  });
});
