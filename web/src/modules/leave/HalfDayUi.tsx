import { halfTimesKey } from './halfDayModel';
import type { HalfDay, LeaveRequest } from './leaveTypes';
import { useLeaveTranslation } from './useLeaveTranslation';

/** T-0253: a half and its clock times in words: "First half: 08:00 to 12:00" (the next day said for a night shift). */
export function useHalfDayText(): (half: HalfDay) => string {
  const { t } = useLeaveTranslation();
  return (half) => t(halfTimesKey(half), { part: t(`half.part.${half.day_part}`), start: half.start_time, end: half.end_time });
}

/** The half of a half-day request under its type; nothing for a request of whole days. */
export function HalfDayLine({ request }: { request: Pick<LeaveRequest, 'half_day'> }) {
  const text = useHalfDayText();
  if (!request.half_day) return null;
  return <span className="block text-xs font-normal text-muted-foreground">{text(request.half_day)}</span>;
}
