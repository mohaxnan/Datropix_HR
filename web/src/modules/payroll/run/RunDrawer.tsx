import { type ReactNode, type RefObject, useState } from 'react';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** The stages under the head of the page: the focus goes there when what had it is gone. */
export const RUN_STAGES_ID = 'run-stages';

/** A panel beside the run for what belongs to it but not on its page: the summary, the left-out people, attendance. */
export function RunDrawer({
  title,
  description,
  returnTo,
  onClose,
  children,
}: {
  title: ReactNode;
  description?: ReactNode;
  /** Where the focus goes when the button that opened the panel is gone by then (it stood in a popover). */
  returnTo?: RefObject<HTMLElement | null>;
  onClose: () => void;
  children: ReactNode;
}) {
  const { t } = usePayrollTranslation();
  const [opener] = useState(() => document.activeElement);
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DrawerContent
        className="max-w-2xl"
        closeLabel={t('runPage.close')}
        {...(description ? {} : { 'aria-describedby': undefined })}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          const back = returnTo?.current ?? opener;
          if (back instanceof HTMLElement && back.isConnected && back !== document.body) back.focus();
          // The line that opened the panel goes away once its reason does.
          else document.getElementById(RUN_STAGES_ID)?.focus();
        }}
      >
        <div className="flex flex-col gap-1 border-b border-border px-4 py-4 sm:px-6">
          <DialogTitle>{title}</DialogTitle>
          {description ? <DialogDescription>{description}</DialogDescription> : null}
        </div>
        <div className="flex min-h-0 grow flex-col gap-4 overflow-y-auto px-4 py-4 sm:px-6">{children}</div>
      </DrawerContent>
    </Dialog>
  );
}
