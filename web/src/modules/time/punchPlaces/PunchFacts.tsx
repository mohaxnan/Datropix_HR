import { CircleAlertIcon, CircleCheckIcon, CircleHelpIcon, CopyIcon, MapPinIcon, MapPinOffIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, Ltr, usePick } from '@/modules/approvals/approvalsUi';
import { saudiDateOf, saudiTimeOf } from '../timeModel';
import type { PunchRecord } from '../timeTypes';
import { useTimeTranslation } from '../useTimeTranslation';
import { mayHavePosition, placeLine } from './punchFactsModel';
import { type PunchPosition, punchPlacesApi } from './punchPlacesApi';

const VERDICT_LOOK = {
  INSIDE: { tone: 'success', icon: CircleCheckIcon },
  OUTSIDE: { tone: 'warning', icon: MapPinOffIcon },
  NOT_CHECKED: { tone: 'muted', icon: CircleHelpIcon },
} as const;

/** The place facts of one punch: verdict chip (text + shape), accuracy and flags. Never a coordinate, never "verified". */
export function PunchPlaceFacts({ punch }: { punch: PunchRecord }) {
  const { t } = useTimeTranslation();
  const pick = usePick();
  const line = placeLine(punch, pick);
  const look = VERDICT_LOOK[punch.verdict];
  return (
    <span className="flex flex-col items-start gap-1">
      <Badge tone={look.tone} icon={look.icon}>
        {t(line.key, line.values)}
      </Badge>
      {punch.accuracy_m !== null ? <span className="text-xs text-muted-foreground">{t('punchView.accuracy', { n: punch.accuracy_m })}</span> : null}
      {punch.flags
        .filter((flag) => flag !== 'OUTSIDE_FENCE')
        .map((flag) => (
          <Badge key={flag} tone="danger" icon={CircleAlertIcon}>
            {t(`punchView.flag.${flag}`)}
          </Badge>
        ))}
    </span>
  );
}

/** "Show position" for one punch: only for the holder of `time.punch_position.read`, only where coordinates may be kept. */
export function PositionButton({ punch, onOpen }: { punch: PunchRecord; onOpen: (punch: PunchRecord) => void }) {
  const { t } = useTimeTranslation();
  const dates = useDateFormatters();
  const canRead = usePermissions().can(PERMISSION.timePunchPositionRead);
  if (!canRead || !mayHavePosition(punch)) return null;
  return (
    <Button
      type="button"
      size="sm"
      variant="outline"
      onClick={() => onOpen(punch)}
      aria-label={t('punchView.position.openFor', { date: dates.civil(saudiDateOf(punch.punched_at)), time: saudiTimeOf(punch.punched_at) })}
    >
      <MapPinIcon aria-hidden="true" />
      {t('punchView.position.open')}
    </Button>
  );
}

type Read = { step: 'idle' } | { step: 'reading' } | { step: 'shown'; position: PunchPosition } | { step: 'none' } | { step: 'failed'; failure: ApiFailure };

/**
 * One punch in detail, and its kept coordinates on request (T-0242 W3). The coordinates are read only when HR presses
 * "show coordinates" (each read is audited by the server, the dialog says so first), live only in this dialog's
 * memory and are gone when it closes. Text and a copy button only: no map link until the Owner picks a map (O1).
 */
export function PunchPositionDialog({ punch, onClose }: { punch: PunchRecord; onClose: () => void }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [read, setRead] = useState<Read>({ step: 'idle' });
  const [copied, setCopied] = useState<'done' | 'failed' | null>(null);
  const canCopy = typeof navigator !== 'undefined' && typeof navigator.clipboard?.writeText === 'function';

  async function show() {
    setRead({ step: 'reading' });
    const outcome = await callApi(() => punchPlacesApi.punchPosition(client, punch.id));
    if (outcome.ok) setRead({ step: 'shown', position: outcome.data });
    else if (outcome.failure.code === 'NOT_FOUND') setRead({ step: 'none' });
    else setRead({ step: 'failed', failure: outcome.failure });
  }

  async function copy(position: PunchPosition) {
    try {
      await navigator.clipboard.writeText(`${position.latitude}, ${position.longitude}`);
      setCopied('done');
    } catch {
      setCopied('failed');
    }
  }

  return (
    <Dialog open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <DialogContent closeLabel={t('punchPlaces.close')}>
        <DialogTitle>{t('punchView.position.title')}</DialogTitle>
        <DialogDescription>
          {t('punchView.position.of', {
            date: dates.civil(saudiDateOf(punch.punched_at)),
            time: saudiTimeOf(punch.punched_at),
            direction: t(`direction.${punch.direction}`),
          })}
        </DialogDescription>
        <div className="flex flex-col gap-3 text-sm">
          <PunchPlaceFacts punch={punch} />
          <InlineMessage tone="info">{t('punchView.position.audited')}</InlineMessage>
          {read.step === 'shown' ? (
            <div className="flex flex-col gap-2 rounded-card border border-border p-3">
              <dl className="grid grid-cols-1 gap-x-4 gap-y-1 sm:grid-cols-3">
                <dt className="text-muted-foreground">{t('punchView.position.latitude')}</dt>
                <dd className="sm:col-span-2">
                  <Ltr>{read.position.latitude}</Ltr>
                </dd>
                <dt className="text-muted-foreground">{t('punchView.position.longitude')}</dt>
                <dd className="sm:col-span-2">
                  <Ltr>{read.position.longitude}</Ltr>
                </dd>
                {read.position.accuracy_m !== null ? (
                  <>
                    <dt className="text-muted-foreground">{t('punchView.position.accuracy')}</dt>
                    <dd className="sm:col-span-2">{t('punchView.accuracy', { n: read.position.accuracy_m })}</dd>
                  </>
                ) : null}
              </dl>
              <p className="text-xs text-muted-foreground">{t('punchView.position.rounded')}</p>
              {canCopy ? (
                <div>
                  <Button type="button" size="sm" variant="outline" onClick={() => void copy(read.position)}>
                    <CopyIcon aria-hidden="true" />
                    {t('punchView.position.copy')}
                  </Button>
                </div>
              ) : null}
              <div role="status" aria-live="polite" className="text-xs">
                {copied === 'done' ? t('punchView.position.copied') : copied === 'failed' ? t('punchView.position.copyFailed') : null}
              </div>
            </div>
          ) : read.step === 'none' ? (
            <InlineMessage tone="warning" role="status">
              {t('punchView.position.none')}
            </InlineMessage>
          ) : read.step === 'failed' ? (
            read.failure.kind === 'denied' ? (
              <InlineMessage tone="danger" role="alert">
                {t('punchView.position.denied')}
              </InlineMessage>
            ) : (
              <ApiFailureState failure={read.failure} onRetry={() => void show()} headingLevel={3} />
            )
          ) : null}
        </div>
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose}>
            {t('punchPlaces.close')}
          </Button>
          {read.step === 'idle' || read.step === 'reading' ? (
            <Button type="button" onClick={() => void show()} disabled={read.step === 'reading'}>
              {read.step === 'reading' ? t('punchPlaces.loading') : t('punchView.position.show')}
            </Button>
          ) : null}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
