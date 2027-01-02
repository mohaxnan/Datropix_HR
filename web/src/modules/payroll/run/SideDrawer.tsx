import { ArrowLeftIcon, ArrowRightIcon, XIcon } from 'lucide-react';
import { Dialog as DialogPrimitive } from 'radix-ui';
import { type FormEvent, type ReactNode, createContext, useContext, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { useThemeScope } from '@/lib/themeScope';
import { cn } from '@/lib/utils';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { usePayrollTranslation } from '../usePayrollTranslation';

// The narrow drawer of the run page (T-0278 S3): a person, one amount, and the forms that change it. One opened from
// another lies over it at the same place, so going back is closing it.

const OverAnother = createContext(false);

export function SideDrawer({
  title,
  hideTitle = false,
  description,
  back = false,
  onClose,
  locked = false,
  action,
  footer,
  children,
}: {
  title: string;
  /** The approved drawer has no title: a screen reader still hears whose it is. */
  hideTitle?: boolean;
  /** Under the title, for everybody. */
  description?: ReactNode;
  /** Opened from another drawer: the last button leads back to it. */
  back?: boolean;
  onClose: () => void;
  /** Something is being saved: the drawer stays. */
  locked?: boolean;
  /** Beside the last button. */
  action?: ReactNode;
  /** Its own buttons instead of the last one. */
  footer?: ReactNode;
  children: ReactNode;
}) {
  const { t } = usePayrollTranslation();
  const scope = useThemeScope();
  const over = useContext(OverAnother);
  const [opener] = useState(() => document.activeElement);
  return (
    <DialogPrimitive.Root open onOpenChange={(open) => (open || locked ? undefined : onClose())}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay data-theme-scope={scope} className={cn('fixed inset-0 z-50', !over && 'bg-foreground/40')} />
        <DialogPrimitive.Content
          data-theme-scope={scope}
          data-slot="drawer-content"
          data-side="end"
          {...(description ? {} : { 'aria-describedby': undefined })}
          className="fixed inset-y-0 end-0 z-50 flex w-full max-w-105 flex-col border-s border-border bg-card text-card-foreground shadow-lg outline-none"
          // A form starts at its first field; a list of names stays closed until it is asked for.
          onOpenAutoFocus={(event) => {
            const first = event.target instanceof HTMLElement ? event.target.querySelector<HTMLElement>('form :is(input, textarea, select)') : null;
            if (!first || first.matches('[role="combobox"], :disabled')) return;
            event.preventDefault();
            first.focus();
          }}
          onCloseAutoFocus={(event) => {
            event.preventDefault();
            const taken = document.activeElement !== null && document.activeElement !== document.body;
            if (!taken && opener instanceof HTMLElement && opener.isConnected) opener.focus();
          }}
          // Escape in a field with an open list of suggestions closes the list, not the form.
          onEscapeKeyDown={(event) => {
            const field = event.target;
            if (field instanceof HTMLElement && field.matches('[role="combobox"][aria-expanded="true"]')) event.preventDefault();
          }}
        >
          <OverAnother.Provider value>
            <div className="flex min-h-0 grow flex-col gap-4 overflow-y-auto *:shrink-0 px-5.5 pb-4.5">
              {/* The title and the way out stay while a long list is scrolled. */}
              <div className="sticky top-0 z-10 -mx-5.5 flex items-start justify-between gap-3 bg-card px-5.5 pt-4.5 pb-2">
                <div className={cn('min-w-0 pt-0.5', hideTitle && !description && 'sr-only')}>
                  <DialogPrimitive.Title className={cn('text-lg font-semibold wrap-anywhere', hideTitle && 'sr-only')}>{title}</DialogPrimitive.Title>
                  {description ? <DialogPrimitive.Description className="mt-1 text-sm text-muted-foreground">{description}</DialogPrimitive.Description> : null}
                </div>
                <DialogPrimitive.Close
                  disabled={locked}
                  aria-label={t('drawer.dismiss')}
                  className={cn('ms-auto inline-flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-input border border-input bg-card hover:bg-accent max-md:size-11', focusRingClasses)}
                >
                  <XIcon className="size-4" aria-hidden="true" />
                </DialogPrimitive.Close>
              </div>
              {children}
            </div>
            <div className="flex flex-wrap items-center gap-2 border-t border-border px-5.5 py-4.5">
              {footer ?? (
                <>
                  <Button type="button" variant="outline" className="max-md:h-11" disabled={locked} onClick={onClose}>
                    {t(back ? 'drawer.back' : 'drawer.close')}
                  </Button>
                  {action}
                </>
              )}
            </div>
          </OverAnother.Provider>
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}

/** Whose drawer it is: the first letter, the name, and his number with his job. */
export function PersonHead({ name, code, job, children }: { name: string; code: string; job?: string | null; /** At the end of the line: the steps to the next person. */ children?: ReactNode }) {
  return (
    <div className="flex items-center gap-2.5">
      <span className="flex size-9 shrink-0 items-center justify-center rounded-badge bg-chip-neutral text-sm" aria-hidden="true">
        {[...name.trim()][0]}
      </span>
      <div className="min-w-0 grow">
        <p className="font-semibold wrap-anywhere">{name}</p>
        <p className="text-sm text-muted-foreground">
          <bdi dir="ltr">{code}</bdi>
          {job ? ` · ${job}` : null}
        </p>
      </div>
      {children}
    </div>
  );
}

/** The person before and the person after with the same item; at an end the button stays, and does nothing. */
export function Steps({ onPrevious, onNext }: { onPrevious: (() => void) | null; onNext: (() => void) | null }) {
  const { t } = usePayrollTranslation();
  const steps = [
    { key: 'previous', go: onPrevious, Icon: ArrowLeftIcon },
    { key: 'next', go: onNext, Icon: ArrowRightIcon },
  ] as const;
  return (
    <div className="flex shrink-0 gap-1.5">
      {steps.map(({ key, go, Icon }) => (
        <Button
          key={key}
          type="button"
          variant="outline"
          size="icon"
          className="size-9 aria-disabled:cursor-default aria-disabled:opacity-50 max-md:size-11"
          // Not `disabled`: at the last person the focus stays on the button that was pressed.
          aria-disabled={go === null}
          aria-label={t(`drawer.${key}`)}
          onClick={() => go?.()}
        >
          <Icon className="rtl:rotate-180" aria-hidden="true" />
        </Button>
      ))}
    </div>
  );
}

export interface Fact {
  label: string;
  value: ReactNode;
}

/** Facts one under the other: what it is at the start, its value at the end. */
export function FactRows({ facts, bare = false }: { facts: readonly Fact[]; /** Inside a card that has its own frame. */ bare?: boolean }) {
  return (
    <dl className={cn('flex flex-col gap-3.5 text-sm', !bare && 'rounded-card border border-border px-3.5 py-3')}>
      {facts.map(({ label, value }) => (
        <div key={label} className="flex items-baseline justify-between gap-4">
          <dt className="text-muted-foreground">{label}</dt>
          <dd className="text-end wrap-anywhere">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/** A form of the run page as a drawer. It takes what the centred form dialog of the other pages takes, so one form serves both. */
export function DrawerForm({
  title,
  description,
  saving,
  savingLabel,
  failure,
  denied,
  onClose,
  onSubmit,
  submitLabel,
  submitDisabled = false,
  hideCancel = false,
  unsaved,
  children,
}: {
  title: string;
  description?: ReactNode;
  saving: boolean;
  savingLabel?: string;
  failure: ApiFailure | null;
  denied?: string;
  onClose: () => void;
  /** True when a field was wrong: the first one gets the focus. */
  onSubmit: () => Promise<boolean> | boolean;
  submitLabel?: string;
  submitDisabled?: boolean;
  /** It is saved already: nothing is left to cancel. */
  hideCancel?: boolean;
  /** Something typed would be lost by closing. Left out: anything that was typed or chosen since it opened. */
  unsaved?: boolean;
  children?: ReactNode;
}) {
  const { t } = usePayrollTranslation();
  const form = useRef<HTMLFormElement>(null);
  const over = useContext(OverAnother);
  const [touched, setTouched] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const asks = !hideCancel && (unsaved ?? touched);
  async function submit(event: FormEvent) {
    event.preventDefault();
    const at = document.activeElement;
    const wrong = await onSubmit();
    if (!wrong) {
      // The fields are locked while it is saved, and a locked field loses the focus: it goes back to where it was.
      requestAnimationFrame(() => {
        const lost = document.activeElement === document.body || document.activeElement?.contains(form.current);
        if (lost && at instanceof HTMLElement && form.current?.contains(at)) at.focus({ preventScroll: true });
      });
      return;
    }
    const from = document.activeElement;
    requestAnimationFrame(() => {
      const moved = document.activeElement !== from && form.current?.contains(document.activeElement);
      if (!moved) form.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
    });
  }
  return (
    <SideDrawer title={title} description={description} back={over && !hideCancel} locked={saving} onClose={() => (asks ? setLeaving(true) : onClose())}>
      <form ref={form} noValidate onChange={() => setTouched(true)} onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
        {failure ? <SaveFailureMessage failure={failure} denied={denied} /> : null}
        {children}
        <Button type="submit" className="mt-1 w-full max-md:h-11" disabled={saving || submitDisabled}>
          {saving ? (savingLabel ?? t('drawer.saving')) : submitLabel}
        </Button>
      </form>
      {leaving ? (
        <FormDialog
          title={t('drawer.leave.title')}
          description={t('drawer.leave.text')}
          saving={false}
          failure={null}
          hasErrors={false}
          dismissLabel={t('drawer.leave.stay')}
          submitLabel={t('drawer.leave.go')}
          submitVariant="destructive"
          onClose={() => setLeaving(false)}
          onSubmit={() => {
            setLeaving(false);
            onClose();
            return false;
          }}
        />
      ) : null}
    </SideDrawer>
  );
}
