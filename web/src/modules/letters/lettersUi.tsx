import { BadgeCheckIcon, BanIcon, CircleMinusIcon, CircleXIcon, ClockIcon, DownloadIcon, type LucideIcon, TriangleAlertIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { SaveFailureMessage } from '@/components/states/ApiFailureState';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { Badge, Ltr, TableRegion } from '@/modules/approvals/approvalsUi';
import { lettersApi } from './lettersApi';
import { saveBlob } from './lettersModel';
import type { Letter, LetterStatus } from './lettersTypes';
import { useLettersTranslation } from './useLettersTranslation';

export const thClasses = 'px-3 py-2.5 text-start font-medium';
export const tdClasses = 'px-3 py-2.5 text-start align-top';

type Tone = 'muted' | 'info' | 'success' | 'danger' | 'warning';

const STATUS_LOOK: Record<LetterStatus, { tone: Tone; icon: LucideIcon }> = {
  PENDING: { tone: 'info', icon: ClockIcon },
  ISSUED: { tone: 'success', icon: BadgeCheckIcon },
  REJECTED: { tone: 'danger', icon: CircleXIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
  REVOKED: { tone: 'warning', icon: BanIcon },
  ISSUE_FAILED: { tone: 'danger', icon: TriangleAlertIcon },
};

/** Letter status = icon shape + text (never colour alone). */
export function LetterStatusBadge({ status }: { status: LetterStatus }) {
  const { t } = useLettersTranslation();
  const look = STATUS_LOOK[status] ?? STATUS_LOOK.PENDING;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`status.${status}`)}
    </Badge>
  );
}

/**
 * Downloads the PDF of an ISSUED letter (the browser saves `<reference>.pdf`). The failure of the
 * last attempt is kept for the row that asked, so the table can show it next to that row.
 */
export function useLetterDownload() {
  const client = useApiClient();
  const [busy, setBusy] = useState<string | null>(null);
  const [failed, setFailed] = useState<{ id: string; failure: ApiFailure } | null>(null);

  async function download(letter: Letter) {
    setBusy(letter.id);
    setFailed(null);
    const outcome = await callApi(() => lettersApi.pdf(client, letter.id));
    setBusy(null);
    if (!outcome.ok) {
      setFailed({ id: letter.id, failure: outcome.failure });
      return;
    }
    const blob = outcome.data instanceof Blob ? outcome.data : new Blob([outcome.data as BlobPart], { type: 'application/pdf' });
    saveBlob(`${letter.reference}.pdf`, blob);
  }

  return { busy, failed, download };
}

/** One letters table for both lists; `employee` renders the employee cell (HR view), `actions` the row actions. */
export function LettersTable({
  letters,
  caption,
  employee,
  actions,
  failureFor,
}: {
  letters: readonly Letter[];
  caption: string;
  employee?: (letter: Letter) => ReactNode;
  actions: (letter: Letter) => ReactNode;
  failureFor?: (letter: Letter) => ApiFailure | null;
}) {
  const { t } = useLettersTranslation();
  const dates = useDateFormatters();
  return (
    <TableRegion label={caption}>
      <table className="stack-table w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={thClasses}>{t('col.letter')}</th>
            {employee ? <th scope="col" className={thClasses}>{t('col.employee')}</th> : null}
            <th scope="col" className={thClasses}>{t('col.language')}</th>
            <th scope="col" className={thClasses}>{t('col.requested')}</th>
            <th scope="col" className={thClasses}>{t('col.status')}</th>
            <th scope="col" className={thClasses}>{t('col.actions')}</th>
          </tr>
        </thead>
        <tbody>
          {letters.map((letter) => {
            const failure = failureFor?.(letter) ?? null;
            return (
              <tr key={letter.id} className="border-t border-border">
                <th scope="row" className={thClasses}>
                  {t(`type.${letter.letter_type}`)}
                  <span className="block text-xs font-normal text-muted-foreground">
                    <Ltr>{letter.reference}</Ltr>
                    {letter.addressee ? <> · {letter.addressee}</> : null}
                  </span>
                </th>
                {employee ? <td data-label={t('col.employee')} className={tdClasses}>{employee(letter)}</td> : null}
                <td data-label={t('col.language')} className={tdClasses}>{t(`language.${letter.language}`)}</td>
                <td data-label={t('col.requested')} className={tdClasses}>{dates.instant(letter.created_at)}</td>
                <td data-label={t('col.status')} className={tdClasses}>
                  <LetterStatusBadge status={letter.status} />
                  {letter.status === 'ISSUED' && letter.issued_on ? (
                    <span className="mt-1 block text-xs text-muted-foreground">{t('col.issuedOn', { date: dates.civil(letter.issued_on) })}</span>
                  ) : null}
                  {letter.status === 'PENDING' && letter.approval_request_id ? (
                    <Link href={`/requests/${letter.approval_request_id}`} className="mt-1 block text-xs text-primary underline-offset-4 hover:underline">
                      {t('col.openRequest')}
                    </Link>
                  ) : null}
                </td>
                <td className={tdClasses}>
                  <div className="flex flex-wrap gap-2">{actions(letter)}</div>
                  {failure ? (
                    <div className="mt-2">
                      <SaveFailureMessage failure={failure} />
                    </div>
                  ) : null}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </TableRegion>
  );
}

/** "Download PDF" for an ISSUED letter (the accessible name carries the letter reference). */
export function DownloadButton({ letter, busy, onClick }: { letter: Letter; busy: boolean; onClick: () => void }) {
  const { t } = useLettersTranslation();
  if (letter.status !== 'ISSUED') return null;
  return (
    <Button
      type="button"
      size="sm"
      variant="outline"
      disabled={busy}
      onClick={onClick}
      aria-label={`${busy ? t('action.downloading') : t('action.download')} ${letter.reference}`}
    >
      <DownloadIcon aria-hidden="true" />
      {busy ? t('action.downloading') : t('action.download')}
    </Button>
  );
}
