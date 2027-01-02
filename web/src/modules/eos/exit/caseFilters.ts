import type { Settlement } from '../eosTypes';
import { type ExitCase, type ExitCaseStatus, type ExitInitiator, type ExitReason, dueState, leavesThisWeek } from './exitModel';

export type SettlementState = NonNullable<ExitCase['settlement_status']> | 'PAID';

/** What the list is narrowed to. The ticked states are joined by "or", everything else by "and". */
export interface CaseFilters {
  q: string;
  week: boolean;
  statuses: readonly ExitCaseStatus[];
  from: string;
  to: string;
  reason: ExitReason | '';
  by: ExitInitiator | '';
  settlement: SettlementState | '';
  source: 'request' | 'direct' | '';
  late: boolean;
}
export const NO_FILTERS: CaseFilters = { q: '', week: false, statuses: [], from: '', to: '', reason: '', by: '', settlement: '', source: '', late: false };
const PANEL = ['from', 'to', 'reason', 'by', 'settlement', 'source', 'late'] as const;
/** How many of the filters behind the button are set. */
export const panelCount = (f: CaseFilters) => PANEL.filter((key) => f[key]).length;
/** The filters behind the button taken off; the search and the ticked states stay. */
export const withoutPanel = (f: CaseFilters): CaseFilters => ({ ...NO_FILTERS, q: f.q, week: f.week, statuses: f.statuses });

/** Settlement id → settlement; null = the reader may not see them, or they could not be read. */
export type Settlements = ReadonlyMap<string, Settlement> | null;
export const settlementOf = (c: ExitCase, all: Settlements) => (c.settlement_id ? all?.get(c.settlement_id) : undefined);
/** Whether the payment is recorded; undefined = not known. */
export function paidOf(c: ExitCase, all: Settlements): boolean | undefined {
  if (!all) return undefined;
  const found = settlementOf(c, all);
  return found ? !!found.payment : c.settlement_id ? undefined : false;
}

/** `names`: what the search looks in. */
export function fits(c: ExitCase, f: CaseFilters, today: string, all: Settlements, names: string): boolean {
  const words = f.q.trim().toLocaleLowerCase();
  const paid = paidOf(c, all);
  return (
    (!words || names.toLocaleLowerCase().includes(words)) &&
    (!f.week || leavesThisWeek(c, today)) &&
    (f.statuses.length === 0 || f.statuses.includes(c.status)) &&
    (!f.from || c.last_working_day >= f.from) &&
    (!f.to || c.last_working_day <= f.to) &&
    (!f.reason || c.legal_reason === f.reason) &&
    (!f.by || c.initiated_by === f.by) &&
    (!f.settlement || (f.settlement === 'PAID' ? paid === true : c.settlement_status === f.settlement && paid !== true)) &&
    (!f.source || (f.source === 'request') === !!c.resignation_request_id) &&
    (!f.late || dueState(c, paid) !== null)
  );
}
