import { type ReactNode, useEffect, useRef } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import type { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { Editing } from './useSavedPart';

/** Under a part that was changed: save or take it back, and what came of it. */
export function SaveLine<D>({
  editing,
  of = 'list',
  refused,
  waiting = false,
  atOnce = false,
  onSave,
  onDiscard,
  now,
}: {
  editing: Editing<D>;
  /** What was changed, for the words about somebody else's change. */
  of?: 'list' | 'setting';
  /** The refusal stands at its field: what to say here. */
  refused?: string;
  /** What the change does is still being read: saving waits for it. */
  waiting?: boolean;
  /** A change is saved as soon as it is made: the buttons come only when that did not work, and the focus stays where it is when it did. */
  atOnce?: boolean;
  onSave: () => void;
  onDiscard?: () => void;
  /** What is saved now, in words. */
  now: ReactNode;
}) {
  const { t } = usePayrollTranslation();
  const { dirty, conflict, saving, note } = editing;
  const topRef = useRef<HTMLDivElement>(null);
  // The save line goes away with the change: the keyboard goes on from what came of it.
  useEffect(() => {
    if (conflict || (note && !(atOnce && note.kind === 'saved'))) topRef.current?.focus();
  }, [note, conflict, atOnce]);
  function discard() {
    onDiscard?.();
    editing.discard();
  }
  return (
    <>
      <div ref={topRef} tabIndex={-1} className="outline-none empty:hidden">
        {conflict ? (
          <InlineMessage tone="warning" role="alert">
            <p className="font-semibold">{t(`paySettings.team.conflict.${of}`)}</p>
            <div className="my-2">
              <p>{t('paySettings.team.conflict.now')}</p>
              {now}
            </div>
            <div className="flex flex-wrap gap-2">
              <Button type="button" variant="outline" className="max-md:h-11" disabled={saving} onClick={discard}>
                {t('paySettings.team.conflict.take')}
              </Button>
              <Button type="button" variant="outline" className="max-md:h-11" disabled={saving} onClick={() => void editing.save({ over: true })}>
                {t('paySettings.team.conflict.over')}
              </Button>
            </div>
          </InlineMessage>
        ) : note?.kind === 'saved' && !dirty ? (
          <InlineMessage tone="success" role="status">
            {t('paySettings.team.saved')}
          </InlineMessage>
        ) : note?.kind === 'lost' || note?.kind === 'notSaved' ? (
          <InlineMessage tone="warning" role="alert">
            {t(`paySettings.team.${note.kind}`)}
          </InlineMessage>
        ) : note?.kind === 'refused' ? (
          refused ? (
            <InlineMessage tone="danger" role="alert">
              {refused}
            </InlineMessage>
          ) : (
            <SaveFailureMessage failure={note.failure} />
          )
        ) : null}
      </div>
      {dirty && !conflict && !(atOnce && note === null) ? (
        <div className="flex flex-wrap items-center gap-2.5">
          <Button type="button" className="max-md:h-11" aria-disabled={saving || waiting || undefined} aria-busy={saving || undefined} onClick={() => (saving || waiting ? undefined : onSave())}>
            {t(saving ? 'paySettings.team.saving' : 'paySettings.team.save')}
          </Button>
          <Button type="button" variant="outline" className="max-md:h-11" disabled={saving} onClick={discard}>
            {t('paySettings.cancel')}
          </Button>
          <p className="text-sm text-muted-foreground">{t('paySettings.team.unsaved')}</p>
        </div>
      ) : null}
    </>
  );
}

/** Asked when a page with unsaved changes is left. */
export function LeaveQuestion({ guard }: { guard: ReturnType<typeof useLeaveGuard> }) {
  const { t } = usePayrollTranslation();
  if (!guard.asking) return null;
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : guard.stay())}>
      <DialogContent closeLabel={t('common.close')}>
        <DialogTitle>{t('paySettings.team.leave.title')}</DialogTitle>
        <DialogDescription>{t('paySettings.team.leave.text')}</DialogDescription>
        <DialogFooter>
          <Button type="button" variant="outline" className="max-md:h-11" onClick={guard.leave}>
            {t('paySettings.team.leave.go')}
          </Button>
          <Button type="button" className="max-md:h-11" onClick={guard.stay}>
            {t('paySettings.team.leave.stay')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
