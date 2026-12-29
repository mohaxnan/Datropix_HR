import { CircleCheckIcon, XIcon } from 'lucide-react';
import { Toast } from 'radix-ui';
import { useEffect, useState } from 'react';
import { focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** Something was done; the number tells two equal messages apart. */
export interface Said {
  id: number;
  text: string;
}

/**
 * The message lies over an open drawer, dialog or menu, so it would take the first Escape for itself. That press is meant
 * for what the person works in: the message goes, and the same press reaches the layer under it (q967-6).
 */
function passOn(event: KeyboardEvent) {
  const { target, key } = event;
  if (!(target instanceof HTMLElement) || target.closest('[data-run-toast]')) return;
  if (!document.querySelector('[role="dialog"], [role="alertdialog"], [role="menu"]')) return;
  // After the message is gone: until then the layer under it does not listen.
  setTimeout(() => (target.isConnected ? target : document.body).dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })));
}

/** "Calculated", "Saved": said once, on the screen and to a screen reader, without moving the page. */
export function RunToast({ said }: { said: Said | null }) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  useEffect(() => setOpen(said !== null), [said]);
  return (
    <Toast.Provider duration={6000} label={t('runPage.toast.label')} swipeDirection="down">
      {said ? (
        <Toast.Root
          key={said.id}
          open={open}
          onOpenChange={setOpen}
          onEscapeKeyDown={passOn}
          data-run-toast=""
          className="flex items-center gap-2.5 rounded-input bg-primary py-2 ps-4 pe-2 text-sm text-primary-foreground shadow-lg"
        >
          <CircleCheckIcon className="size-4 shrink-0" aria-hidden="true" />
          <Toast.Description>{said.text}</Toast.Description>
          <Toast.Close className={cn('inline-flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-input max-md:size-11', focusRingClasses)} aria-label={t('runPage.toast.close')}>
            <XIcon className="size-4" aria-hidden="true" />
          </Toast.Close>
        </Toast.Root>
      ) : null}
      <Toast.Viewport
        label={t('runPage.toast.region')}
        className="pointer-events-none fixed inset-x-4 bottom-20 z-50 mx-auto flex w-fit max-w-xl flex-col outline-none [&>*]:pointer-events-auto"
      />
    </Toast.Provider>
  );
}
