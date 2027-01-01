import { InfoIcon, PencilIcon } from 'lucide-react';
import { Tooltip } from 'radix-ui';
import { type ReactNode, useRef, useState } from 'react';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { NoteSign, noteClasses } from './RowNote';

// The head of a column of the run's table (T-0278 S9): its name, cut when it is long, and how the column is worked out.

/** The sign in the head of a column that explains it. */
export function ColumnInfo({ label, rule }: { label: string; rule: readonly string[] }) {
  const { t } = usePayrollTranslation();
  if (rule.length === 0) return null;
  return (
    <NoteSign icon={InfoIcon} label={t('columnRule.about', { name: label })} className="font-normal text-muted-foreground" data-column-info="">
      <ul className="flex flex-col gap-1.5">
        {rule.map((key) => (
          <li key={key}>{t(`columnRule.${key}`)}</li>
        ))}
      </ul>
    </NoteSign>
  );
}

/**
 * A long name ends in dots. What stands in brackets after it has a line of its own, small; the number that tells two
 * items of one name apart is never cut off. `own`: amounts are entered in this column by hand.
 */
export function CutName({ label, own, ownId }: { label: string; /** The word for it: it describes the column (`ownId`) and is no part of its name. */ own?: string; ownId?: string }) {
  const [, whole = label, number = ''] = /^(.*?)( \(\d+\))?$/s.exec(label) ?? [];
  const [, name = whole, more = ''] = /^(.*\S)( \([^()]+\))$/s.exec(whole) ?? [];
  return (
    <span className="flex flex-col items-center">
      <span className="flex items-center">
        <span data-cut-name="" className="max-w-44 truncate">
          {name}
        </span>
        {number ? <span className="whitespace-pre">{number}</span> : null}
        {own ? <PencilIcon className="ms-1.5 size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" /> : null}
      </span>
      {more ? <span data-cut-name="" className="max-w-44 truncate text-xs font-normal text-muted-foreground">{more}</span> : null}
      {own ? <span id={ownId} data-own="" aria-hidden="true" className="text-xs font-normal text-muted-foreground"> {own}</span> : null}
    </span>
  );
}

/** The whole name of a cut head, under the pointer and at the keyboard's focus; nothing where the name is whole. */
export function WholeName({ label, children }: { label: string; children: ReactNode }) {
  const head = useRef<HTMLSpanElement>(null);
  const [open, setOpen] = useState(false);
  const isCut = () => {
    return [...(head.current?.querySelectorAll('[data-cut-name]') ?? [])].some((name) => name.scrollWidth > name.clientWidth);
  };
  return (
    <Tooltip.Root open={open} onOpenChange={(next) => setOpen(next && isCut())}>
      <Tooltip.Trigger asChild>
        <span ref={head} className="inline-flex align-middle">
          {children}
        </span>
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content data-theme-scope="payroll" sideOffset={4} collisionPadding={16} className={noteClasses}>
          {label}
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}
