import type { AvailableType } from './approvalsTypes';

type TypeRef = Pick<AvailableType, 'module' | 'code'>;

/** Built-in types an employee fills on their module's own screen (dates, balances, the day's punches…). */
const MODULE_SCREENS: Readonly<Record<string, string>> = {
  leave: '/leave/mine',
  attendance: '/time/attendance',
  time: '/time/attendance',
  letters: '/letters/mine',
  loans: '/loans/mine',
};

/** Built-in types with no screen that sends them, although their module has one for another type. */
const NO_SCREEN: readonly string[] = ['loan_change'];

/** The employee's screen of a built-in type; null = none (or a company-defined type, which has the form). */
export function ownScreen(type: TypeRef): string | null {
  if (!type.module || NO_SCREEN.includes(type.code)) return null;
  return MODULE_SCREENS[type.module] ?? null;
}

/** Where a built-in type without an employee screen starts: the text, and the staff page if there is one. */
const STAFF_STARTS = {
  payroll_run: { text: 'payroll_run', href: '/payroll/runs' },
  eos_settlement: { text: 'eos_settlement', href: '/eos/settlements' },
  discipline_penalty: { text: 'discipline_penalty', href: '/discipline/violations' },
  loan_change: { text: 'loan_change', href: null },
} as const;

export type StartText = keyof typeof STAFF_STARTS | 'own_screen' | 'module';

/** What to tell someone who opens `/requests/new/<code>` of a built-in type (T-0188). */
export function startOf(type: TypeRef): { text: StartText; href: string | null } {
  const staff = Object.entries(STAFF_STARTS).find(([code]) => code === type.code)?.[1];
  if (staff) return staff;
  const screen = ownScreen(type);
  return { text: screen ? 'own_screen' : 'module', href: screen };
}
