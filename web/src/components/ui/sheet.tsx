// shadcn/ui Sheet (Radix Dialog), adapted for RTL: the panel is anchored to the inline-START edge
// (right in Arabic, left in English) with logical positioning only. Radix provides the focus trap,
// Escape / backdrop close and focus return to the trigger.
import { XIcon } from 'lucide-react';
import { Dialog as SheetPrimitive } from 'radix-ui';
import type { ComponentProps } from 'react';
import { cn } from '@/lib/utils';

export const Sheet = SheetPrimitive.Root;
export const SheetTrigger = SheetPrimitive.Trigger;
export const SheetTitle = SheetPrimitive.Title;

type SheetContentProps = ComponentProps<typeof SheetPrimitive.Content> & {
  /** Accessible name of the close button (from i18n). */
  closeLabel: string;
};

export function SheetContent({ className, children, closeLabel, ...props }: SheetContentProps) {
  return (
    <SheetPrimitive.Portal>
      <SheetPrimitive.Overlay data-slot="sheet-overlay" className="fixed inset-0 z-40 bg-foreground/40" />
      <SheetPrimitive.Content
        data-slot="sheet-content"
        data-side="start"
        className={cn(
          'fixed inset-y-0 start-0 z-50 flex w-(--sidebar-width) max-w-full flex-col border-e border-sidebar-border bg-sidebar text-sidebar-foreground shadow-lg outline-none',
          className,
        )}
        {...props}
      >
        {children}
        <SheetPrimitive.Close
          className="absolute end-2 top-2 inline-flex size-(--control-height) items-center justify-center rounded-input text-sidebar-foreground hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
          aria-label={closeLabel}
        >
          <XIcon className="size-4" aria-hidden="true" />
        </SheetPrimitive.Close>
      </SheetPrimitive.Content>
    </SheetPrimitive.Portal>
  );
}
