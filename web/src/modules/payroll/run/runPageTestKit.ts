import { screen, waitFor, within } from '@testing-library/react';
import type { UserEvent } from '@testing-library/user-event';

// How a person works on the run page (T-0278 S2), for its tests in both languages: the actions beside the main one stand
// in the ⋮ menu, attendance behind its chip, the summary and the left-out people in a panel.

const MENU = { name: /^(إجراءات أخرى على المسير|More actions for this run)$/ };
const REPORT = { name: /^(عرض ملخص المسير|View run summary)$/ };
const CHIP = { name: /^(كشف الحضور|Attendance sheet):/ };
const DETAILS = { name: /^(تفاصيل الحضور في المسير|Attendance details in this run)$/ };
const LEFT_OUT = { name: /^(الموظفون المستبعدون|Left-out employees)/ };
const EXPORT = { name: /^(تصدير|Export)$/ };
const CUSTOMISE = { name: /^(تخصيص العرض|Customise view)$/ };
const FILTER = { name: /^(تصفية|Filter)/ };

/** Presses one of the other actions of the run. */
export async function runAction(user: UserEvent, name: string | RegExp) {
  await user.click(await screen.findByRole('button', MENU));
  await user.click(await screen.findByRole('menuitem', { name }));
}

/** What the menu of the run offers now, by name; empty when there is no menu. It is closed again. */
export async function runActions(user: UserEvent): Promise<string[]> {
  const button = screen.queryByRole('button', MENU);
  if (!button) return [];
  await user.click(button);
  // The menu may hold only the reason why the run cannot be deleted.
  const names = within(await screen.findByRole('menu')).queryAllByRole('menuitem').map((item) => item.textContent?.trim() ?? '');
  await user.keyboard('{Escape}');
  await waitFor(() => { if (screen.queryByRole('menu')) throw new Error('the menu is still open'); });
  return names;
}

/** Opens the panel of the run summary. */
export async function openSummary(user: UserEvent) {
  await user.click(await screen.findByRole('button', REPORT));
  return within(await screen.findByRole('dialog', { name: /^(ملخص المسير|Run summary)$/ }));
}

/** The chip of the attendance sheet, once its state is read. */
export const sheetChip = () => screen.findByRole('button', CHIP);

/** What the chip says when it is pressed. */
export async function openSheetState(user: UserEvent) {
  await user.click(await sheetChip());
  return within(await screen.findByRole('dialog', { name: /^(كشف الحضور|Attendance sheet)$/ }));
}

/** Everything the run takes from attendance, in its panel. */
export async function openAttendance(user: UserEvent) {
  await user.click((await openSheetState(user)).getByRole('button', DETAILS));
  return within(await screen.findByRole('dialog', { name: /^(الحضور في هذا المسير|Attendance in this run)$/ }));
}

/** The panel of the people the run does not pay. */
export async function openLeftOut(user: UserEvent) {
  await user.click(await screen.findByRole('button', LEFT_OUT));
  return within(await screen.findByRole('dialog'));
}
export const queryLeftOut = () => screen.queryByRole('button', LEFT_OUT);

/** Presses a choice of the table's export menu. */
export async function exportTable(user: UserEvent, name: string | RegExp) {
  await user.click(await screen.findByRole('button', EXPORT));
  await user.click(await screen.findByRole('menuitem', { name }));
}

/** What the export menu offers now, by name. It is closed again. */
export async function exportChoices(user: UserEvent): Promise<string[]> {
  await user.click(await screen.findByRole('button', EXPORT));
  const names = (await screen.findAllByRole('menuitem')).map((item) => item.textContent?.trim() ?? '');
  await user.keyboard('{Escape}');
  await waitFor(() => { if (screen.queryByRole('menu')) throw new Error('the menu is still open'); });
  return names;
}

/** Opens (or closes) the panel with the layout and the columns, or the one with the filters. */
export const customise = async (user: UserEvent) => user.click(await screen.findByRole('button', CUSTOMISE));
export const openFilters = async (user: UserEvent) => user.click(await screen.findByRole('button', FILTER));
