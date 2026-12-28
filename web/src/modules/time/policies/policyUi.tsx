import { type ReactNode, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { useScheduleTranslation } from '../useScheduleTranslation';
import { POLICY_REFUSALS, type TimePolicyKind, countsForEarlierDays } from './policyModel';

/**
 * Said before a policy is saved or deleted (q897-1): it has no start date, so what is saved also counts for earlier
 * days. Only for the kinds where that is so (`countsForEarlierDays`); the other kinds get no sentence.
 * `deleting`: the sentence of the delete dialog instead of those of the form.
 */
export function NoStartDateNotice({ kind, deleting = false }: { kind: TimePolicyKind; deleting?: boolean }) {
  const { t } = useScheduleTranslation();
  if (!countsForEarlierDays(kind)) return null;
  if (deleting) return <InlineMessage tone="warning">{t('policies.noStartDate.delete')}</InlineMessage>;
  return (
    <InlineMessage tone="warning">
      <p className="font-medium">{t('policies.noStartDate.title')}</p>
      <p className="mt-1">{t('policies.noStartDate.pay')}</p>
      <p className="mt-1">{t('policies.noStartDate.requests')}</p>
      <p className="mt-1">{t('policies.noStartDate.changes')}</p>
    </InlineMessage>
  );
}

/** Yes / no for deleting a policy; a refusal (LAST_POLICY, STALE_VERSION) stays in the dialog in our words. */
export function DeletePolicyDialog({
  title,
  children,
  blocked = false,
  onConfirm,
  onClose,
}: {
  title: string;
  children: ReactNode;
  /** It cannot be deleted (the last one of its kind): the dialog only says why. */
  blocked?: boolean;
  /** The failure to show, or null when done (the caller closes the dialog). */
  onConfirm: () => Promise<ApiFailure | null>;
  onClose: () => void;
}) {
  const { t } = useScheduleTranslation();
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
      <DialogContent closeLabel={t('common.close')}>
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription asChild>
          <div className="flex flex-col gap-2">{children}</div>
        </DialogDescription>
        {failure ? <PolicyRefusal failure={failure} /> : null}
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose} disabled={busy}>
            {blocked ? t('common.close') : t('common.cancel')}
          </Button>
          {blocked ? null : (
            <Button type="button" variant="destructive" onClick={() => void confirm()} disabled={busy}>
              {busy ? t('common.working') : t('policies.deleteDo')}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** A refused policy call: the server's codes in our sentences (LAST_POLICY, STALE_VERSION…), else the general failure. */
export function PolicyRefusal({ failure }: { failure: ApiFailure }) {
  const { t } = useScheduleTranslation();
  const codes = [...new Set(failure.details.map((detail) => detail.code).filter((code) => POLICY_REFUSALS.has(code)))];
  if (codes.length === 0) return <SaveFailureMessage failure={failure} />;
  return (
    <InlineMessage tone="danger" role="alert">
      {codes.map((code) => (
        <p key={code}>{t(`policies.refused.${code}`)}</p>
      ))}
    </InlineMessage>
  );
}
