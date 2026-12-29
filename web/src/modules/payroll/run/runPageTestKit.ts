import { screen, waitFor, within } from '@testing-library/react';
import type { UserEvent } from '@testing-library/user-event';

// How a person works on the run page (T-0278 S2), for its tests in both languages: the actions beside the main one stand
// in the ⋮ menu, attendance behind its chip, the summary and the left-out people in a panel.

const MENU = { name: /^(إجراءات أخرى على المسير|More actions for this run)$/ };
const REPORT = { name: /^(عرض تقرير الرواتب|View payroll report)$/ };
const CHIP = { name: /^(كشف الحضور|Attendance sheet):/ };
const DETAILS = /^(تفاصيل الحضور في المسير|Attendance details in this run)$/;
const LEFT_OUT = { name: /^(الموظفون المستبعدون|Left-out employees)/ };
const EXPORT = { name: /^(تصدير|رفع وتصدير|Export|Upload and export)$/ };
const UPLOAD = /^(رفع إضافات وخصومات|Upload additions and deductions)$/;
const NOTES = /^(ملاحظات المسير|Run notes)$/;
const ENTRIES = /^(الإضافات والحسميات والعمل الإضافي|Additions, deductions and overtime)$/;
const PICK = /^(اختيار موظفين|Select employees)$/;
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

/** The equation of the new view leads to the net instead of the cost. */
export const showNet = async (user: UserEvent) => user.click(await screen.findByRole('button', { name: /^(صافي الرواتب|Net pay)$/, pressed: false }));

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
  await runAction(user, DETAILS);
  return within(await screen.findByRole('dialog', { name: /^(الحضور في هذا المسير|Attendance in this run)$/ }));
}

/** What is worth knowing about the run and asks for nothing now. */
export async function openNotes(user: UserEvent) {
  await runAction(user, NOTES);
  return within(await screen.findByRole('dialog', { name: NOTES }));
}

/** Every entry of the month in one list, instead of the table. */
export const openEntries = (user: UserEvent) => runAction(user, ENTRIES);

/** Back from the list to the table. */
export const openEmployees = async (user: UserEvent) =>
  user.click(await screen.findByRole('button', { name: /^(العودة إلى جدول الموظفين|Back to the employee table)$/ }));

/** What the sign beside a name says, where the tooltip says it. */
export async function rowNote(user: UserEvent, row: HTMLElement) {
  await user.click(within(row).getByRole('button', { name: /^(تنبيه|\d+ تنبيه|\d+ warning|معلومات عن هذا الراتب|About this pay)/ }));
  return screen.findByRole('tooltip');
}

/** Turns on the boxes beside the names. */
export const pickPeople = (user: UserEvent) => runAction(user, PICK);

/** The panel behind a line of the page: its button, and the panel's title. */
export async function openLine(user: UserEvent, button: string | RegExp) {
  await user.click(await screen.findByRole('button', { name: button }));
  return within(await screen.findByRole('dialog'));
}

/** Closes the panel or dialog on top. */
export async function closePanel(user: UserEvent) {
  await user.keyboard('{Escape}');
  await waitFor(() => { if (screen.queryByRole('dialog')) throw new Error('the panel is still open'); });
}

/** Opens the upload of an Excel file: from the table's menu, or before the calculation and in the list by its button. */
export async function openUpload(user: UserEvent) {
  const button = await screen.findByRole('button', { name: new RegExp(`${UPLOAD.source}|${EXPORT.name.source}`) });
  await user.click(button);
  if (!UPLOAD.test(button.textContent ?? '')) await user.click(await screen.findByRole('menuitem', { name: UPLOAD }));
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

/** Why an amount is added, changed or deleted: the form asks for it (T-0278 S3). What was typed before stays. */
export async function giveReason(user: UserEvent, area: { queryByRole: typeof screen.queryByRole }, reason = 'طلب الإدارة') {
  const field = area.queryByRole('textbox', { name: /^(السبب|سبب التعديل|سبب الحذف|Reason)/ });
  if (!(field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) || field.value !== '') return;
  await user.click(field);
  await user.paste(reason);
}

/** Saves or deletes an entry as a person does: the reason first, then the button. */
export async function confirmWith(user: UserEvent, area: { queryByRole: typeof screen.queryByRole; getByRole: typeof screen.getByRole }, name: string | RegExp) {
  await giveReason(user, area);
  await user.click(area.getByRole('button', { name }));
}
