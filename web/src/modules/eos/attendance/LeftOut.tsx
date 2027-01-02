import type { Schemas } from '@datropix/api-client';
import { useDateFormatters } from '@/lib/date';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useDuration } from '@/modules/time/timeUi';
import { useEosTranslation } from '../useEosTranslation';

/** The days of a sheet somebody let the settlement go on without: how much is neither added nor deducted, who said so and why. */
export function LeftOut({ leftOut: out }: { leftOut: Schemas['SettlementLeftOut'] }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const duration = useDuration();
  const pick = usePick();
  const minutes = [
    ['late', out.late_minutes],
    ['early', out.early_leave_minutes],
    ['short', out.short_minutes],
    ['overtimeApproved', out.overtime_approved_minutes],
    ['overtimeWaiting', out.overtime_waiting_minutes],
  ] as const;
  const parts = [
    ...(out.absent_days > 0 ? [t('attendance.leftOut.absent', { number: out.absent_days })] : []),
    ...minutes.filter(([, value]) => value > 0).map(([key, value]) => `${t(`attendance.col.${key}`)}: ${duration(value)}`),
  ];
  return (
    <div className="flex flex-col gap-1 text-sm">
      <p className="font-medium">{t('attendance.leftOut.text', { number: out.days })}</p>
      {parts.length > 0 ? (
        <ul className="list-disc ps-5">
          {parts.map((part) => (
            <li key={part}>{part}</li>
          ))}
        </ul>
      ) : (
        <p>{t('attendance.leftOut.nothing')}</p>
      )}
      <p className="text-muted-foreground">
        {t('attendance.did.DISMISSED')} {out.by ? pick(out.by.full_name_ar, out.by.full_name_en) : t('attendance.noRecord')} · {dates.instant(out.at)}
      </p>
      <p className="wrap-anywhere whitespace-pre-line">{t('attendance.because', { reason: out.reason })}</p>
    </div>
  );
}
