import { CircleAlertIcon, InfoIcon, type LucideIcon, TriangleAlertIcon } from 'lucide-react';
import { Tooltip } from 'radix-ui';
import { type ReactNode, useState } from 'react';
import { focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { RiyalText } from '../RiyalText';
import { usePayrollTranslation } from '../usePayrollTranslation';

export interface RowNotes {
  /** Those that can mean a wrong amount. */
  money: readonly string[];
  /** What is missing, or what the system did by itself. */
  general: readonly string[];
  /** What the reader should know; no warning. */
  facts: readonly string[];
}

/** All tooltips of the table share one delay. */
export const RowNoteProvider = ({ children }: { children: ReactNode }) => <Tooltip.Provider delayDuration={150}>{children}</Tooltip.Provider>;

/**
 * What the calculation says about one person's pay, behind one small sign beside his name: under the pointer, at the
 * keyboard's focus and at a tap. His panel says everything.
 */
export function RowNote({ name, notes: { money, general, facts } }: { name: string; notes: RowNotes }) {
  const { t } = usePayrollTranslation();
  const warnings = money.length + general.length;
  if (warnings + facts.length === 0) return null;
  const Icon = money.length > 0 ? CircleAlertIcon : general.length > 0 ? TriangleAlertIcon : InfoIcon;
  const list = (items: readonly string[], look?: string) =>
    items.map((text) => (
      <li key={text} className={look}>
        <RiyalText>{text}</RiyalText>
      </li>
    ));
  return (
    <NoteSign
      icon={Icon}
      label={`${warnings > 0 ? t('table.hasWarnings', { count: warnings }) : t('runPage.rowNote.facts')} (${name})`}
      className={money.length > 0 ? 'text-danger-fg' : general.length > 0 ? 'text-warning-fg' : 'text-muted-foreground'}
      data-row-note={money.length > 0 ? 'money' : general.length > 0 ? 'general' : 'facts'}
    >
      <ul className="flex flex-col gap-1.5">
        {list(money, 'font-semibold text-danger-fg')}
        {list(general)}
        {list(facts, 'text-muted-foreground')}
      </ul>
    </NoteSign>
  );
}

export const noteClasses = 'z-50 max-w-80 rounded-card border border-border bg-popover p-3 text-sm text-popover-foreground shadow-lg';

/** A small sign that says something under the pointer, at the keyboard's focus and at a tap. */
export function NoteSign({
  icon: Icon,
  label,
  className,
  children,
  ...data
}: { icon: LucideIcon; label: string; className: string; children: ReactNode } & { [name: `data-${string}`]: string }) {
  const [open, setOpen] = useState(false);
  return (
    <Tooltip.Root open={open} onOpenChange={setOpen}>
      <Tooltip.Trigger asChild>
        <button
          type="button"
          {...data}
          aria-label={label}
          className={cn('inline-flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-badge max-md:size-11', className, focusRingClasses)}
          // A tap has no pointer over it: the library would close the note it just opened.
          onPointerDown={(event) => event.preventDefault()}
          onClick={(event) => {
            event.preventDefault();
            setOpen(true);
          }}
        >
          <Icon className="size-3.5" aria-hidden="true" />
        </button>
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content data-theme-scope="payroll" sideOffset={4} collisionPadding={16} className={noteClasses}>
          {children}
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}
