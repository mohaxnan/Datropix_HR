import { CalendarCheckIcon, CalendarClockIcon, CalendarXIcon, type LucideIcon, TriangleAlertIcon } from 'lucide-react';
import type { Schemas } from '@datropix/api-client';
import { Badge } from '@/modules/approvals/approvalsUi';
import { useEosTranslation } from '../useEosTranslation';
import type { SheetState } from './attendanceModel';

const LOOK: Record<SheetState, { tone: 'muted' | 'info' | 'success' | 'warning'; icon: LucideIcon }> = {
  NOT_ASKED: { tone: 'muted', icon: CalendarClockIcon },
  PENDING: { tone: 'info', icon: CalendarClockIcon },
  CONFIRMED: { tone: 'success', icon: CalendarCheckIcon },
  DISMISSED: { tone: 'warning', icon: CalendarXIcon },
};

/** Where the review of the last days stands. Decided, but for other days than today's, it is no longer good. */
export function SheetBadge({ sheet }: { sheet: Pick<Schemas['SettlementSheet'], 'state' | 'changed'> }) {
  const { t } = useEosTranslation();
  const changed = (sheet.state === 'CONFIRMED' || sheet.state === 'DISMISSED') && sheet.changed;
  const look = changed ? { tone: 'warning' as const, icon: TriangleAlertIcon } : (LOOK[sheet.state] ?? LOOK.NOT_ASKED);
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`attendance.badge.${changed ? 'CHANGED' : sheet.state}`)}
    </Badge>
  );
}
