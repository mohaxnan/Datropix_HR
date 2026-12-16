import { type FormEvent, type ReactNode, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { usePeopleTranslation } from './usePeopleTranslation';

/**
 * The shell of every people add/edit dialog: title, error summary or save failure, fields, Save /
 * Cancel. Closing is blocked while saving. After a failed check, focus moves to the first invalid field;
 * on closing it goes back to the button that opened the dialog.
 */
export function FormDialog({
  title,
  description,
  saving,
  failure,
  hasErrors,
  onClose,
  onSubmit,
  submitLabel,
  submitVariant = 'default',
  cancelLabel,
  children,
}: {
  title: string;
  description?: ReactNode;
  saving: boolean;
  failure: ApiFailure | null;
  hasErrors: boolean;
  onClose: () => void;
  /** Returns true when the form had errors (focus then moves to the first one). */
  onSubmit: () => Promise<boolean> | boolean;
  submitLabel?: string;
  submitVariant?: 'default' | 'destructive';
  /** Where "Cancel" could be read as the action itself. */
  cancelLabel?: string;
  children?: ReactNode;
}) {
  const { t } = usePeopleTranslation();
  const formRef = useRef<HTMLFormElement>(null);
  // Opened from state, not from a Radix trigger: the button that opened it gets the focus back here.
  const [opener] = useState(() => document.activeElement);

  function restoreFocus(event: Event) {
    event.preventDefault();
    if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    const invalid = await onSubmit();
    if (invalid) {
      requestAnimationFrame(() => formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
    }
  }

  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.cancel')} onCloseAutoFocus={restoreFocus}>
        <DialogTitle>{title}</DialogTitle>
        {description ? <DialogDescription>{description}</DialogDescription> : null}
        <form ref={formRef} noValidate onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
          {hasErrors ? (
            <InlineMessage tone="danger" role="alert">
              {t('form.error.summary')}
            </InlineMessage>
          ) : failure ? (
            <SaveFailureMessage failure={failure} />
          ) : null}
          {children}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose} disabled={saving}>
              {cancelLabel ?? t('common.cancel')}
            </Button>
            <Button type="submit" variant={submitVariant} disabled={saving}>
              {saving ? t('common.saving') : (submitLabel ?? t('common.save'))}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
