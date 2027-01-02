import { type FormEvent, type ReactNode, useRef, useState } from 'react';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import { useCompanyTasksTranslation } from './useCompanyTasksWords';

/** A form in a drawer at the side: the title stays above, the buttons stay below while it is scrolled. */
export function SideForm({
  title,
  description,
  submitLabel,
  saving,
  canSubmit = true,
  onSubmit,
  onClose,
  children,
}: {
  title: string;
  description?: string;
  submitLabel: string;
  saving: boolean;
  canSubmit?: boolean;
  /** True when something has to be corrected: the focus then goes to the first such field. */
  onSubmit: () => Promise<boolean> | boolean;
  onClose: () => void;
  children: ReactNode;
}) {
  const { t } = useCompanyTasksTranslation();
  const form = useRef<HTMLFormElement>(null);
  const [opener] = useState(() => document.activeElement);

  async function submit(event: FormEvent) {
    event.preventDefault();
    // A form opened from this one is a part of it for React: its own submit stays its own.
    event.stopPropagation();
    if (await onSubmit()) requestAnimationFrame(() => form.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
  }

  return (
    <Dialog open onOpenChange={(open) => (open || saving ? undefined : onClose())}>
      <DrawerContent
        closeLabel={t('close')}
        {...(description ? {} : { 'aria-describedby': undefined })}
        className="max-w-md"
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          const taken = document.activeElement !== null && document.activeElement !== document.body;
          if (!taken && opener instanceof HTMLElement && opener.isConnected) opener.focus();
        }}
      >
        <div className="flex flex-col gap-1 border-b border-border py-4 ps-6 pe-14">
          <DialogTitle>{title}</DialogTitle>
          {description ? <DialogDescription>{description}</DialogDescription> : null}
        </div>
        <form ref={form} noValidate onSubmit={(event) => void submit(event)} className="flex min-h-0 grow flex-col">
          <div className="flex min-h-0 grow flex-col gap-4 overflow-y-auto px-6 py-4 *:shrink-0">{children}</div>
          <div className="flex justify-end gap-2 border-t border-border px-6 py-3">
            <Button type="button" variant="outline" disabled={saving} onClick={onClose}>
              {t('cancel')}
            </Button>
            <Button type="submit" disabled={saving || !canSubmit}>
              {saving ? t('saving') : submitLabel}
            </Button>
          </div>
        </form>
      </DrawerContent>
    </Dialog>
  );
}
