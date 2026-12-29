import { BanIcon, CircleAlertIcon, InfoIcon, TriangleAlertIcon } from 'lucide-react';
import { type ReactNode, useEffect, useRef } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { cn } from '@/lib/utils';

const ICON = { info: InfoIcon, warning: TriangleAlertIcon, danger: CircleAlertIcon, stop: BanIcon } as const;

/**
 * One thin line of the run page (T-0278 S2): what stands in the way, in a sentence, and the button that does something
 * about it or opens the panel with the rest. `turn` counts the refusals that led here: each one takes the focus.
 */
export function RunLine({ tone, turn = 0, role = turn > 0 ? 'alert' : 'status', className, children, actions }: { tone: keyof typeof ICON; turn?: number; role?: 'alert' | 'status'; className?: string; children: ReactNode; actions?: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (turn > 0) box.current?.focus();
  }, [turn]);
  const Icon = ICON[tone];
  return (
    <div
      ref={box}
      role={role}
      tabIndex={-1}
      data-run-line=""
      className={cn('rounded-input outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background', className)}
    >
      <InlineMessage tone={tone === 'stop' ? 'danger' : tone} className="flex min-h-11 flex-wrap items-center gap-x-3 gap-y-1 py-1.5">
        <Icon className="size-4 shrink-0" aria-hidden="true" />
        <p className="min-w-0 flex-1 basis-60 wrap-anywhere">{children}</p>
        {actions ? <div className="flex flex-wrap items-center gap-2">{actions}</div> : null}
      </InlineMessage>
    </div>
  );
}

export function LineButton({ dialog = false, about, disabled, onClick, children }: { /** It opens a panel. */ dialog?: boolean; /** For a screen reader: which line it belongs to. */ about?: string; disabled?: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <Button type="button" size="sm" variant="outline" className="max-md:h-11" aria-haspopup={dialog ? 'dialog' : undefined} disabled={disabled} onClick={onClick}>
      {children}
      {about ? <span className="sr-only">({about})</span> : null}
    </Button>
  );
}
