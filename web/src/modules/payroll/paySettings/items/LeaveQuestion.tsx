import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { usePayrollTranslation } from '../../usePayrollTranslation';

/** Asked before something typed is lost. `onLeave`: leaving may end on the same page again, so its forms start anew. */
export function LeaveQuestion({
  guard,
  text,
  go,
  onLeave,
  wait,
}: {
  guard: { asking: boolean; stay: () => void; leave: () => void };
  text: string;
  /** Names the way out where it does not lead off the page. */
  go?: string;
  onLeave?: () => void;
  /** Something is being saved: that is said, and leaving is not offered. */
  wait?: string;
}) {
  const { t } = usePayrollTranslation();
  if (!guard.asking) return null;
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : guard.stay())}>
      <DialogContent closeLabel={t('paySettings.loans.leave.stay')}>
        <DialogTitle>{wait ? t('paySettings.items.form.saving') : t('paySettings.loans.leave.title')}</DialogTitle>
        <DialogDescription>{wait ?? text}</DialogDescription>
        <DialogFooter>
          {wait ? null : (
            <Button
              type="button"
              variant="outline"
              onClick={() => {
                guard.leave();
                onLeave?.();
              }}
            >
              {go ?? t('paySettings.loans.leave.go')}
            </Button>
          )}
          <Button type="button" onClick={guard.stay}>
            {t('paySettings.loans.leave.stay')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
