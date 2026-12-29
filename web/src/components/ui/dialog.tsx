// shadcn/ui Dialog (Radix), adapted: logical CSS + tokens only. Two layouts:
// - `DialogContent` — a centered modal (confirmations, details).
// - `DrawerContent` — a full-height panel on the inline-END edge (left in Arabic, right in English), so
//   the side nav (inline-start) stays visible (ux/02-company-admin.md §1).
// Radix gives the focus trap, Escape / backdrop close and focus return to the trigger.
import { XIcon } from 'lucide-react';
import { Dialog as DialogPrimitive } from 'radix-ui';
import type { ComponentProps, ReactNode } from 'react';
import { useThemeScope } from '@/lib/themeScope';
import { cn } from '@/lib/utils';

export const Dialog = DialogPrimitive.Root;
export const DialogTrigger = DialogPrimitive.Trigger;
export const DialogClose = DialogPrimitive.Close;

type ContentProps = ComponentProps<typeof DialogPrimitive.Content> & {
  /** Accessible name of the close (×) button, from i18n. */
  closeLabel: string;
};

function Overlay() {
  return <DialogPrimitive.Overlay data-theme-scope={useThemeScope()} data-slot="dialog-overlay" className="fixed inset-0 z-40 bg-foreground/40" />;
}

function CloseButton({ label }: { label: string }) {
  return (
    <DialogPrimitive.Close
      className="absolute end-2 top-2 inline-flex size-(--control-height) items-center justify-center rounded-input text-muted-foreground hover:bg-accent hover:text-accent-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
      aria-label={label}
    >
      <XIcon className="size-4" aria-hidden="true" />
    </DialogPrimitive.Close>
  );
}

export function DialogContent({ className, children, closeLabel, ...props }: ContentProps) {
  return (
    <DialogPrimitive.Portal>
      <Overlay />
      {/* Centering box: padding keeps the dialog off the screen edges at any width, no transforms. */}
      <div className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-4">
        <DialogPrimitive.Content
          data-slot="dialog-content"
          data-theme-scope={useThemeScope()}
          className={cn(
            'pointer-events-auto relative flex max-h-full w-full max-w-lg flex-col gap-4 overflow-y-auto rounded-card border border-border bg-card p-6 text-card-foreground shadow-lg outline-none',
            className,
          )}
          {...props}
        >
          {children}
          <CloseButton label={closeLabel} />
        </DialogPrimitive.Content>
      </div>
    </DialogPrimitive.Portal>
  );
}

export function DrawerContent({ className, children, closeLabel, ...props }: ContentProps) {
  return (
    <DialogPrimitive.Portal>
      <Overlay />
      <DialogPrimitive.Content
        data-slot="drawer-content"
        data-theme-scope={useThemeScope()}
        data-side="end"
        className={cn(
          'fixed inset-y-0 end-0 z-50 flex w-full max-w-xl flex-col border-s border-border bg-card text-card-foreground shadow-lg outline-none',
          className,
        )}
        {...props}
      >
        {children}
        <CloseButton label={closeLabel} />
      </DialogPrimitive.Content>
    </DialogPrimitive.Portal>
  );
}

export function DialogTitle({ className, ...props }: ComponentProps<typeof DialogPrimitive.Title>) {
  return <DialogPrimitive.Title className={cn('pe-10 text-lg font-semibold', className)} {...props} />;
}

export function DialogDescription({ className, ...props }: ComponentProps<typeof DialogPrimitive.Description>) {
  return <DialogPrimitive.Description className={cn('text-sm text-muted-foreground', className)} {...props} />;
}

export function DialogFooter({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap items-center justify-end gap-2">{children}</div>;
}
