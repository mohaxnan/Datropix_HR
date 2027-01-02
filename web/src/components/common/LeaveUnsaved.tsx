import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';

/**
 * Asks before a page with unsaved changes is left, by a link, by Back or by closing the tab. It stays on the page also while nothing is
 * changed: it tidies the history of the browser. `home`: where leaving goes when there is nothing to go back to.
 */
export function LeaveUnsaved({ when, home = '/admin/settings' }: { when: boolean; home?: string }) {
  const { t } = useTranslation();
  const guard = useLeaveGuard(when, home);
  if (!guard.asking) return null;
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : guard.stay())}>
      <DialogContent closeLabel={t('save.leave.close')}>
        <DialogTitle>{t('save.leave.title')}</DialogTitle>
        <DialogDescription>{t('save.leave.text')}</DialogDescription>
        <DialogFooter>
          <Button type="button" variant="outline" className="max-md:h-11" onClick={guard.leave}>
            {t('save.leave.go')}
          </Button>
          <Button type="button" className="max-md:h-11" onClick={guard.stay}>
            {t('save.leave.stay')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
