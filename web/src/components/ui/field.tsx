// Form building blocks: one look for text inputs and native selects, and one way to wire a field's
// label, help text and error (`aria-describedby`, `aria-invalid`) — ux/README.md "Validation".
import { ChevronDownIcon } from 'lucide-react';
import { type ComponentProps, type ReactNode, useId } from 'react';
import { useControlLook } from '@/lib/themeScope';
import { cn } from '@/lib/utils';

/** Visible keyboard focus for focusable containers (tab panels, scroll regions) — WCAG 2.4.7. */
export const focusRingClasses =
  'outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background';

/** Visible focus for a table row moved to by script (box-shadow rings don't paint on `<tr>`). */
export const rowFocusClasses =
  'outline-none focus-visible:bg-accent focus-visible:outline-2 focus-visible:outline-ring focus-visible:-outline-offset-2';

export const controlClasses =
  'h-(--control-height) w-full rounded-input border border-input bg-card px-3 text-sm text-foreground outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background disabled:cursor-not-allowed disabled:opacity-60 aria-invalid:border-danger-border aria-invalid:ring-danger-border';

export function Input({ className, ...props }: ComponentProps<'input'>) {
  return <input className={cn(controlClasses, className)} {...props} />;
}

/**
 * In the payroll settings the border is light and the chevron stands inside, off the edge. The chevron and the text say that
 * it is a control, so the border may be lighter than 3:1 (WCAG 1.4.11); a wrong value keeps its red border.
 */
export function Select({ className, ...props }: ComponentProps<'select'>) {
  const look = useControlLook();
  if (look !== 'settings') return <select className={cn(controlClasses, className)} {...props} />;
  return (
    // The place and the size belong to the box; the control fills it.
    <span className={cn('relative inline-flex w-full align-middle', className)}>
      <select className={cn(controlClasses, 'appearance-none border-border', className, 'm-0 w-full max-w-none min-w-0 pe-9')} {...props} />
      <ChevronDownIcon aria-hidden="true" className={cn('pointer-events-none absolute inset-y-0 end-3 my-auto size-4', props.disabled && 'opacity-60')} />
    </span>
  );
}

export interface FieldControlProps {
  id: string;
  'aria-describedby'?: string;
  'aria-invalid'?: true;
  /** Announces "required" (the visual `*` is hidden from screen readers). */
  'aria-required'?: true;
}

interface FieldProps {
  label: ReactNode;
  /** Beside the label, outside of it, e.g. an `InfoMark`. */
  mark?: ReactNode;
  /** Help text under the control. */
  hint?: ReactNode;
  /** Error text under the control (also marks the control invalid). */
  error?: ReactNode;
  required?: boolean;
  /** Renders the control with the ids it must carry. */
  children: (control: FieldControlProps) => ReactNode;
  className?: string;
}

/** A labelled control with optional help and error text, all linked for assistive tech. */
export function Field({ label, mark, hint, error, required, children, className }: FieldProps) {
  const id = useId();
  const hintId = `${id}-hint`;
  const errorId = `${id}-error`;
  const describedBy = [hint ? hintId : null, error ? errorId : null].filter(Boolean).join(' ') || undefined;
  return (
    <div className={cn('flex flex-col gap-1.5', className)}>
      <div className="flex items-center gap-1">
        <label htmlFor={id} className="text-sm font-medium">
          {label}
          {required ? (
            <span aria-hidden="true" className="text-danger-fg">
              {' '}*
            </span>
          ) : null}
        </label>
        {mark}
      </div>
      {children({
        id,
        'aria-describedby': describedBy,
        'aria-invalid': error ? true : undefined,
        'aria-required': required ? true : undefined,
      })}
      {hint ? (
        <p id={hintId} className="text-xs text-muted-foreground">
          {hint}
        </p>
      ) : null}
      {error ? (
        <p id={errorId} className="text-xs font-medium text-danger-fg">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** An inline message box (save failed, read-only note…). `alert` is announced at once. */
export function InlineMessage({
  tone = 'info',
  role,
  children,
  className,
}: {
  tone?: 'info' | 'danger' | 'success' | 'warning';
  role?: 'alert' | 'status';
  children: ReactNode;
  className?: string;
}) {
  const toneClasses = {
    info: 'border-info-border bg-info-bg text-info-fg',
    danger: 'border-danger-border bg-danger-bg text-danger-fg',
    success: 'border-success-border bg-success-bg text-success-fg',
    warning: 'border-warning-border bg-warning-bg text-warning-fg',
  }[tone];
  return (
    <div role={role} className={cn('rounded-input border px-4 py-3 text-sm', toneClasses, className)}>
      {children}
    </div>
  );
}
