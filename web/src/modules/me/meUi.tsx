import { DownloadIcon, type LucideIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { saveBlob } from '@/modules/letters/lettersModel';
import { Sar } from '@/modules/payroll/payrollUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { meApi } from './meApi';
import type { MyPayslipItem, PdfLanguage } from './meTypes';
import { useMeTranslation } from './useMeTranslation';

export const linkClasses =
  'rounded-input text-sm font-medium text-primary outline-none underline-offset-4 hover:underline focus-visible:ring-2 focus-visible:ring-ring';

/** The PDF language follows the UI language (Arabic first). */
export function usePdfLanguage(): PdfLanguage {
  const { i18n } = useTranslation();
  return i18n.language === 'en' ? 'EN' : 'AR';
}

/**
 * Downloads the PDF of one of my payslips (`payslip-YYYY-MM.pdf`). The failure of the last attempt is
 * kept for the row that asked, so the list can show it next to that row.
 */
export function usePayslipDownload() {
  const client = useApiClient();
  const language = usePdfLanguage();
  const [busy, setBusy] = useState<string | null>(null);
  const [failed, setFailed] = useState<{ runId: string; failure: ApiFailure } | null>(null);

  async function download(slip: Pick<MyPayslipItem, 'run_id' | 'month'>) {
    setBusy(slip.run_id);
    setFailed(null);
    const outcome = await callApi(() => meApi.payslipPdf(client, slip.run_id, language));
    setBusy(null);
    if (!outcome.ok) {
      setFailed({ runId: slip.run_id, failure: outcome.failure });
      return;
    }
    const blob = outcome.data instanceof Blob ? outcome.data : new Blob([outcome.data as BlobPart], { type: 'application/pdf' });
    saveBlob(`payslip-${slip.month}.pdf`, blob);
  }

  return { busy, failed, download };
}

/** "Download PDF" for one payslip; the visible text starts the accessible name (WCAG 2.5.3). */
export function PayslipDownloadButton({
  monthLabel,
  busy,
  onClick,
  size = 'sm',
}: {
  monthLabel: string;
  busy: boolean;
  onClick: () => void;
  size?: 'sm' | 'default';
}) {
  const { t } = useMeTranslation();
  const text = busy ? t('payslips.downloading') : t('payslips.download');
  return (
    <Button type="button" size={size} variant="outline" disabled={busy} onClick={onClick}>
      <DownloadIcon aria-hidden="true" />
      {text} <span className="sr-only">{monthLabel}</span>
    </Button>
  );
}

/**
 * One home section. The page loads the summary once, so loading / error are page states; a card
 * only renders its own empty text. Mobile first: full width, then 2 / 3 columns.
 */
export function MeCard({
  id,
  title,
  icon: Icon,
  aside,
  footer,
  className,
  children,
}: {
  id: string;
  title: string;
  icon: LucideIcon;
  aside?: ReactNode;
  footer?: { href: string; label: string };
  className?: string;
  children: ReactNode;
}) {
  const headingId = `me-${id}-title`;
  return (
    <section
      aria-labelledby={headingId}
      data-testid={`me-${id}`}
      className={cn('flex min-w-0 flex-col gap-3 rounded-card border border-border bg-card p-4 text-card-foreground sm:p-5', className)}
    >
      <header className="flex flex-wrap items-center gap-2">
        <Icon aria-hidden="true" className="size-5 shrink-0 text-muted-foreground" />
        <h2 id={headingId} className="flex-1 text-base font-semibold">
          {title}
        </h2>
        {aside}
      </header>
      <div className="flex min-w-0 flex-1 flex-col gap-3">{children}</div>
      {footer ? (
        <footer>
          <Link href={footer.href} className={linkClasses}>
            {footer.label}
          </Link>
        </footer>
      ) : null}
    </section>
  );
}

/** A count chip: text, never colour alone. */
export function CountChip({ children, tone = 'muted' }: { children: ReactNode; tone?: 'muted' | 'warning' }) {
  return (
    <span
      className={cn(
        'inline-flex items-center whitespace-nowrap rounded-badge border px-2 py-0.5 text-xs font-medium tabular-nums',
        tone === 'warning' ? 'border-warning-border bg-warning-bg text-warning-fg' : 'border-border bg-muted text-muted-foreground',
      )}
    >
      {children}
    </span>
  );
}

/** The empty line inside a card. */
export function CardEmpty({ children }: { children: ReactNode }) {
  return <p className="text-sm text-muted-foreground">{children}</p>;
}

/** Whether his salary was paid, and when, as HR recorded it (T-0150). Nothing for a month that nobody followed. */
export function PaidNote({ payment }: { payment: MyPayslipItem['payment'] }) {
  const { t } = useMeTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  if (!payment) return null;
  const { status, paid_on, method, carried } = payment;
  return (
    <p className="text-xs text-muted-foreground">
      {paid_on && method
        ? t('payslips.paid', { date: dates.civil(paid_on), method: t(`payslips.method.${method}`) })
        : carried
          ? carried.month
            ? t('payslips.carried', { month: monthLabel(carried.month) })
            : t('payslips.carriedNext')
          : t(status === 'NOTHING_TO_PAY' ? 'payslips.nothingToPay' : 'payslips.due')}
    </p>
  );
}

/**
 * Under his net pay (T-0150 slice 3, spec 16 §6.1): unpaid salaries of earlier months handed over with this one, as
 * they were when this month was locked, and what he gets in all. They are not part of the net.
 */
export function MyEarlierSalaries({ net, payment }: { net: number; payment: MyPayslipItem['payment'] }) {
  const { t } = useMeTranslation();
  const monthLabel = useMonthLabel();
  const earlier = payment?.earlier ?? [];
  if (earlier.length === 0) return null;
  const total = Math.max(0, net) + earlier.reduce((sum, one) => sum + one.amount, 0);
  return (
    <dl className="flex flex-col gap-1 text-sm">
      {earlier.map((one) => (
        <div key={one.run_id} className="flex flex-wrap justify-between gap-2">
          <dt>{t('payslips.earlier', { month: monthLabel(one.month) })}</dt>
          <dd className="font-medium">
            <Sar halalas={one.amount} unit />
          </dd>
        </div>
      ))}
      <div className="flex flex-wrap justify-between gap-2 border-t border-border pt-1 font-semibold">
        <dt>{t('payslips.paidOut')}</dt>
        <dd>
          <Sar halalas={total} unit />
        </dd>
      </div>
    </dl>
  );
}
