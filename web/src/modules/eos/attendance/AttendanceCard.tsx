import { useState } from 'react';
import { Link } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import type { Settlement } from '../eosTypes';
import { EOS_PATHS } from '../paths';
import { useEosTranslation } from '../useEosTranslation';
import { SHEET_WARNINGS } from './attendanceModel';
import { SheetBadge } from './SheetBadge';

/** On the settlement: where the review of the last days stands, what is missing, and the way to the days. */
export function AttendanceCard({
  settlement: s,
  rest,
}: {
  settlement: Settlement;
  /** After a change the review is read anew: until then it is not known whether a day changed or is missing. */
  rest: 'known' | 'reading' | 'unread';
}) {
  const { t } = useEosTranslation();
  const sheet = s.attendance_sheet;
  const missing = SHEET_WARNINGS.filter((code) => s.warnings.includes(code));
  // Nobody asked and nothing is missing: there are no days to review.
  const none = !sheet || (sheet.state === 'NOT_ASKED' && missing.length === 0);
  const [stood, setStood] = useState(!none);
  if (rest === 'known' && stood === none) setStood(!none);
  const unknown = rest !== 'known' && stood;
  if (none && !unknown) return null;
  return (
    <section aria-labelledby="eos-attendance" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-center gap-2">
        <h2 id="eos-attendance" className="text-base font-semibold">
          {t('attendance.title')}
        </h2>
        {unknown || !sheet ? null : <SheetBadge sheet={sheet} />}
        <Link href={EOS_PATHS.attendance(s.id)} className="ms-auto inline-flex items-center text-sm text-primary underline-offset-4 hover:underline max-md:min-h-11">
          {t('attendance.open')}
        </Link>
      </div>
      {unknown ? <p role="status" className="text-sm text-muted-foreground">{t(rest === 'reading' ? 'attendance.reading' : 'attendance.unread')}</p> : null}
      {missing.length > 0 ? (
        <InlineMessage tone="warning">
          {missing.map((code) => (
            <p key={code}>
              {t(`attendance.warning.${code}`)}
              {/* It can be asked for only while the settlement is a draft. */}
              {code === 'ATTENDANCE_SHEET_CHANGED' && s.status === 'DRAFT' ? ` ${t('attendance.askAgain')}` : null}
            </p>
          ))}
        </InlineMessage>
      ) : null}
    </section>
  );
}
