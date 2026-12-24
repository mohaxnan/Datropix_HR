import { type ReactNode, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { useTimeTranslation } from '../useTimeTranslation';

const REFUSALS = new Set(['STALE_VERSION', 'IN_USE', 'NOT_FOUND']);

/** A refused punch-places call in our words (STALE_VERSION, IN_USE, NOT_FOUND), else the general failure. */
export function PunchPlacesRefusal({ failure }: { failure: ApiFailure }) {
  const { t } = useTimeTranslation();
  const codes = [...new Set([...failure.details.map((detail) => detail.code), failure.code].filter((code) => REFUSALS.has(code)))];
  if (codes.length === 0) return <SaveFailureMessage failure={failure} />;
  return (
    <InlineMessage tone="danger" role="alert">
      {codes.map((code) => (
        <p key={code}>{t(`punchPlaces.refused.${code}`)}</p>
      ))}
    </InlineMessage>
  );
}

/** Yes / no for a destructive step; a refusal stays in the dialog. `blocked` = it cannot be done: the dialog only says why. */
export function ConfirmDialog({
  title,
  action,
  children,
  blocked = false,
  onConfirm,
  onClose,
}: {
  title: string;
  action: string;
  children: ReactNode;
  blocked?: boolean;
  /** The failure to show, or null when done (the caller closes the dialog). */
  onConfirm: () => Promise<ApiFailure | null>;
  onClose: () => void;
}) {
  const { t } = useTimeTranslation();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function confirm() {
    setBusy(true);
    setFailure(null);
    const outcome = await onConfirm();
    setBusy(false);
    if (outcome) setFailure(outcome);
  }
  return (
    <Dialog open onOpenChange={(open) => (!open && !busy ? onClose() : undefined)}>
      <DialogContent closeLabel={t('punchPlaces.close')}>
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription asChild>
          <div className="flex flex-col gap-2">{children}</div>
        </DialogDescription>
        {failure ? <PunchPlacesRefusal failure={failure} /> : null}
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose} disabled={busy}>
            {blocked ? t('punchPlaces.close') : t('punchPlaces.cancel')}
          </Button>
          {blocked ? null : (
            <Button type="button" variant="destructive" onClick={() => void confirm()} disabled={busy}>
              {busy ? t('punchPlaces.working') : action}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
