import { ChevronDownIcon } from 'lucide-react';
import { type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';
import { type FieldControlProps, Input } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import type { EntryName } from './payrollTypes';
import { usePayrollTranslation } from './usePayrollTranslation';

/**
 * The name of an addition or a deduction (T-0180): write anything, or pick an offered name while
 * typing. A WAI-ARIA combobox: ↑↓ move, Enter picks the marked name, Escape closes the list only.
 */
export function EntryNameField({
  control,
  value,
  items,
  labelOf,
  onType,
  onPick,
}: {
  control: FieldControlProps;
  value: string;
  items: readonly EntryName[];
  labelOf: (item: EntryName) => string;
  onType: (text: string) => void;
  onPick: (item: EntryName) => void;
}) {
  const { t } = usePayrollTranslation();
  const listId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const [open, setOpen] = useState(false);
  /** -1 = nothing marked: Enter then saves the form with what was typed. */
  const [active, setActive] = useState(-1);
  const shown = open && items.length > 0;
  const marked = shown ? items[active] : undefined;
  const optionId = (index: number) => `${listId}-${index}`;

  useEffect(() => {
    if (marked) listRef.current?.children[active]?.scrollIntoView({ block: 'nearest' });
  }, [marked, active]);

  function show(next: boolean) {
    setOpen(next);
    setActive(-1);
  }

  function pick(item: EntryName) {
    onPick(item);
    show(false);
  }

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (items.length === 0) return;
      const down = event.key === 'ArrowDown';
      if (!shown) {
        setOpen(true);
        setActive(down ? 0 : items.length - 1);
      } else if (active < 0) setActive(down ? 0 : items.length - 1);
      else setActive((active + (down ? 1 : -1) + items.length) % items.length);
    } else if (event.key === 'Enter' && marked) {
      event.preventDefault();
      pick(marked);
    } else if (event.key === 'Escape' && shown) {
      show(false);
    }
  }

  return (
    <div className="relative">
      <Input
        {...control}
        ref={inputRef}
        role="combobox"
        autoComplete="off"
        aria-autocomplete="list"
        aria-expanded={shown}
        aria-controls={listId}
        aria-activedescendant={marked ? optionId(active) : undefined}
        placeholder={t('entries.namePlaceholder')}
        value={value}
        className="pe-10"
        onClick={() => setOpen(true)}
        onBlur={() => show(false)}
        onChange={(event) => {
          onType(event.target.value);
          show(true);
        }}
        onKeyDown={onKeyDown}
      />
      {/* For the mouse only: the keyboard has ↓, and the field itself says it has a list. */}
      <button
        type="button"
        tabIndex={-1}
        aria-hidden="true"
        className="absolute inset-y-0 end-0 flex w-10 items-center justify-center text-muted-foreground"
        onMouseDown={(event) => event.preventDefault()}
        onClick={() => {
          inputRef.current?.focus();
          show(!shown);
        }}
      >
        <ChevronDownIcon className="size-4" aria-hidden="true" />
      </button>
      <ul
        ref={listRef}
        id={listId}
        role="listbox"
        aria-label={t('entries.nameList')}
        hidden={!shown}
        className="absolute inset-x-0 top-full z-20 mt-1 max-h-60 overflow-y-auto rounded-card border border-border bg-card py-1 shadow-md"
      >
        {shown
          ? items.map((item, index) => (
              <li
                key={item.code}
                id={optionId(index)}
                role="option"
                aria-selected={index === active}
                // The focus stays in the field.
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => pick(item)}
                onMouseMove={() => setActive(index)}
                className={cn(
                  'flex min-h-11 cursor-pointer flex-wrap items-center justify-between gap-x-3 px-3 py-1.5 text-sm',
                  index === active && 'bg-accent text-accent-foreground',
                )}
              >
                <span className="min-w-0 break-words">{labelOf(item)}</span>{' '}
                {item.listed ? null : <span className="text-xs text-muted-foreground">{t('entries.remembered')}</span>}
              </li>
            ))
          : null}
      </ul>
      <span role="status" aria-live="polite" className="sr-only">
        {open && value.trim() ? t('entries.nameCount', { n: items.length }) : ''}
      </span>
    </div>
  );
}
