import { InfoIcon, TriangleAlertIcon } from 'lucide-react';
import { Popover } from 'radix-ui';
import type { ReactNode } from 'react';
import { useThemeScope } from '@/lib/themeScope';
import { cn } from '@/lib/utils';
import { focusRingClasses } from './field';

/** Around a button inside of an `InfoMark`: pressing it closes the mark, and the focus goes back to the mark. */
export const InfoMarkClose = Popover.Close;

/**
 * A small mark beside a name that opens what is worth knowing about it: by press, so it works with a finger and the keyboard too.
 * `tone` warning: something there needs a look. `label` names the mark.
 */
export function InfoMark({ label, tone = 'info', children }: { label: string; tone?: 'info' | 'warning'; children: ReactNode }) {
  const scope = useThemeScope();
  const Icon = tone === 'warning' ? TriangleAlertIcon : InfoIcon;
  return (
    <Popover.Root>
      <Popover.Trigger asChild>
        <button
          type="button"
          aria-label={label}
          data-info={tone}
          className={cn('inline-flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-badge align-middle max-md:size-11 md:-my-0.5', tone === 'warning' ? 'text-warning-fg' : 'text-muted-foreground hover:text-foreground', focusRingClasses)}
        >
          <Icon aria-hidden="true" className="size-4" />
        </button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          data-theme-scope={scope ?? undefined}
          sideOffset={6}
          collisionPadding={12}
          aria-label={label}
          className="z-50 flex w-72 max-w-(--radix-popover-content-available-width) flex-col gap-2 rounded-card border border-border bg-popover p-3 text-start text-sm text-popover-foreground shadow-lg outline-none"
        >
          {children}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
