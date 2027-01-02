import { PERMISSION } from '@/lib/permissions';
import { CUSTODY_PATHS } from '@/modules/custody/paths';
import { LETTERS_PATHS } from '@/modules/letters/paths';
import { LOANS_PATHS } from '@/modules/loans/paths';
import { TIME_PATHS } from '@/modules/time/paths';
import { TICKETS_PATHS } from '@/modules/tickets/paths';
import { TRIPS_PATHS } from '@/modules/trips/paths';
import type { AvailableType } from './approvalsTypes';

type TypeRef = Pick<AvailableType, 'module' | 'code'>;
type Can = (code: string) => boolean;

interface ModuleScreens {
  /** The user's own page, for himself only. */
  mine: string;
  /** The staff page with that employee chosen, and the module's own permission to file for someone else. */
  forEmployee: (id: string) => string;
  onBehalf: string;
}

/** Asked for by the employee himself only: the server takes no request for somebody else. */
const SELF_ONLY: Readonly<Record<string, string>> = { custody: CUSTODY_PATHS.mine };

const ATTENDANCE: ModuleScreens = {
  mine: TIME_PATHS.attendance,
  forEmployee: (id) => TIME_PATHS.employeeMonth(id),
  onBehalf: PERMISSION.timeCorrectionSubmitOnBehalf,
};

/** Built-in types are filled on their module's own screens (dates, balances, the day's punches…). */
const MODULE_SCREENS: Readonly<Record<string, ModuleScreens>> = {
  leave: {
    mine: '/leave/mine',
    forEmployee: (id) => `/leave/balances?for=${encodeURIComponent(id)}`,
    onBehalf: PERMISSION.leaveSubmitOnBehalf,
  },
  attendance: ATTENDANCE,
  time: ATTENDANCE,
  letters: { mine: LETTERS_PATHS.mine, forEmployee: LETTERS_PATHS.manageFor, onBehalf: PERMISSION.lettersRequestOnBehalf },
  loans: { mine: LOANS_PATHS.mine, forEmployee: LOANS_PATHS.manageFor, onBehalf: PERMISSION.loansRequestOnBehalf },
};

/** Types with a screen of their own, beside the one their module has for its other types. */
const TYPE_SCREENS: Readonly<Record<string, ModuleScreens>> = {
  short_absence: {
    mine: TIME_PATHS.shortAbsences({ ask: true }),
    forEmployee: (id) => TIME_PATHS.shortAbsences({ employee: id, ask: true }),
    // The server has no right of its own for it (T-0207).
    onBehalf: PERMISSION.timeCorrectionSubmitOnBehalf,
  },
  overtime_request: {
    mine: TIME_PATHS.overtimeRequests({ ask: true }),
    forEmployee: (id) => TIME_PATHS.overtimeRequests({ employee: id, ask: true }),
    // The same rights as a short absence (T-0207 slice 2).
    onBehalf: PERMISSION.timeCorrectionSubmitOnBehalf,
  },
  business_trip: { mine: TRIPS_PATHS.ask, forEmployee: TRIPS_PATHS.manageFor, onBehalf: PERMISSION.tripRequestOnBehalf },
  flight_ticket: { mine: TICKETS_PATHS.ask, forEmployee: TICKETS_PATHS.manageFor, onBehalf: PERMISSION.ticketRequestOnBehalf },
};

/** Built-in types that start on a record (a change starts on the loan itself), not on their module's request page. */
const ON_A_RECORD: readonly string[] = ['loan_change', 'leave_change'];

function screensOf(type: TypeRef): ModuleScreens | null {
  if (!type.module || ON_A_RECORD.includes(type.code)) return null;
  return (Object.hasOwn(TYPE_SCREENS, type.code) ? TYPE_SCREENS[type.code] : MODULE_SCREENS[type.module]) ?? null;
}

/**
 * The screen that starts a built-in type; null = none for this user (or a company-defined type, which has
 * the form). With an employee chosen it is the staff screen of that employee, never the user's own page.
 */
export function startScreen(type: TypeRef, subject: string | null, can: Can): string | null {
  if (type.module && type.module in SELF_ONLY) return subject ? null : SELF_ONLY[type.module]!;
  const screens = screensOf(type);
  if (!screens) return null;
  if (!subject) return screens.mine;
  return can(screens.onBehalf) ? screens.forEmployee(subject) : null;
}

/** Where a built-in type without a request screen starts: the text and the page. */
const STAFF_STARTS = {
  payroll_run: '/payroll/runs',
  eos_settlement: '/eos/settlements',
  discipline_penalty: '/discipline/violations',
  violation_report: '/discipline/reports?new=1',
  loan_change: LOANS_PATHS.mine,
  leave_change: '/leave/mine',
} as const;

export type StartText = keyof typeof STAFF_STARTS | 'loan_change_for' | 'leave_change_for' | 'custody_request_for' | 'not_allowed_for' | 'module';

/** What to tell someone who opens `/requests/new/<code>` of a type that `startScreen` has no screen for. */
export function startOf(type: TypeRef, subject: string | null): { text: StartText; href: string | null } {
  if (type.code === 'loan_change' && subject) return { text: 'loan_change_for', href: null };
  if (type.code === 'leave_change' && subject) return { text: 'leave_change_for', href: null };
  if (type.code === 'custody_request' && subject) return { text: 'custody_request_for', href: null };
  if (type.code in STAFF_STARTS) {
    const code = type.code as keyof typeof STAFF_STARTS;
    return { text: code, href: STAFF_STARTS[code] };
  }
  return { text: subject && screensOf(type) ? 'not_allowed_for' : 'module', href: null };
}
