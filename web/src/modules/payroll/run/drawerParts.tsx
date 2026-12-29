import { ChevronDownIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';

// What the drawers of the table's tools are made of (T-0278 S4): sections that open and close, and boxes to tick.

/** One part of a drawer under a line of its own. `count` = how many of it are chosen. */
export function DrawerSection({ title, hint, count, startsOpen = false, children }: { title: string; hint?: string; count?: ReactNode; startsOpen?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(startsOpen);
  const body = useId();
  return (
    <section className="border-b border-border pb-4">
      <h3>
        <button
          type="button"
          aria-expanded={open}
          aria-controls={open ? body : undefined}
          onClick={() => setOpen(!open)}
          className={cn('flex w-full cursor-pointer items-center gap-2 rounded-input text-start max-md:min-h-11', focusRingClasses)}
        >
          <ChevronDownIcon className={cn('size-4 shrink-0', open && 'rotate-180')} aria-hidden="true" />
          <span className="min-w-0 grow">
            <span className="block font-semibold">{title}</span>
            {hint ? (
              <>
                {' '}
                <span className="block text-sm font-normal text-muted-foreground">{hint}</span>
              </>
            ) : null}
          </span>
          {count === undefined ? null : (
            <>
              {' '}
              <bdi dir="ltr" className="shrink-0 rounded-badge bg-primary px-2 py-0.5 text-xs font-semibold text-primary-foreground tabular-nums">
                {count}
              </bdi>
            </>
          )}
        </button>
      </h3>
      {open ? (
        <div id={body} className="mt-2">
          {children}
        </div>
      ) : null}
    </section>
  );
}

/** A box to tick, one under the other. A fixed one stays as it is; `hint` says why. */
export function CheckRow({ name, label, hint, checked, fixed = false, onChange }: { name: string; label: string; hint?: string; checked: boolean; fixed?: boolean; onChange?: (on: boolean) => void }) {
  return (
    <label className={cn('flex min-h-8 items-center gap-3 text-sm max-md:min-h-11', fixed ? 'text-muted-foreground' : 'cursor-pointer')}>
      <input
        type="checkbox"
        name={name}
        className={cn('size-4 shrink-0 accent-primary', focusRingClasses)}
        checked={checked}
        disabled={fixed}
        onChange={(event) => onChange?.(event.target.checked)}
      />
      <span className="min-w-0 wrap-anywhere">
        {label}
        {hint ? <> <span className="block text-xs">{hint}</span></> : null}
      </span>
    </label>
  );
}
