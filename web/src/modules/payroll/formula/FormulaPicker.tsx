import { ChevronDownIcon, PlusIcon, SearchIcon } from 'lucide-react';
import { Popover } from 'radix-ui';
import { type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { normalize } from '@/modules/settings/settingsSearch';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { FormulaPart } from './formulaModel';

export interface PickerChoice {
  key: string;
  part: FormulaPart;
  name: string;
  /** Beside the name, e.g. the sign itself. */
  sign?: string;
  /** What the name alone does not say. */
  about?: string | null;
  /** What else it is found by. */
  also?: string;
}

/** A button with a list to choose a part of the formula from, with a search. The choice is made from the search box. */
export function FormulaPicker({ label, search, empty, choices, disabled, onOpen, onChoose, onChosen }: { label: string; search: string; empty: string; choices: readonly PickerChoice[]; disabled?: boolean; onOpen: () => void; onChoose: (choice: PickerChoice) => void; /** Takes the keyboard after a choice. */ onChosen: () => void }) {
  const [open, setOpen] = useState(false);
  const chosen = useRef(false);
  return (
    <Popover.Root
      open={open}
      onOpenChange={(now) => {
        if (now) {
          chosen.current = false;
          onOpen();
        }
        setOpen(now);
      }}
    >
      <Popover.Trigger asChild>
        <Button type="button" variant="outline" size="sm" className="max-md:h-11" disabled={disabled}>
          <PlusIcon aria-hidden="true" />
          {label}
          <ChevronDownIcon aria-hidden="true" />
        </Button>
      </Popover.Trigger>
      {/* Not in a portal: inside a dialog the list would lie outside of what may be scrolled. */}
      <Popover.Content
        align="start"
        sideOffset={4}
        collisionPadding={12}
        aria-label={label}
        className="z-40 w-72 max-w-(--radix-popover-content-available-width) rounded-card border border-border bg-popover p-2 text-sm text-popover-foreground shadow-lg outline-none"
        onCloseAutoFocus={(event) => {
          // After a choice the keyboard is where it belongs already; otherwise the button gets it back.
          if (chosen.current) event.preventDefault();
        }}
      >
        <Choices
          label={label}
          search={search}
          empty={empty}
          choices={choices}
          onChoose={(choice) => {
            chosen.current = true;
            onChoose(choice);
            setOpen(false);
            // Now and not when the list has gone: that comes with a timer, and a key pressed before it would be lost.
            onChosen();
          }}
        />
      </Popover.Content>
    </Popover.Root>
  );
}

function Choices({ label, search, empty, choices, onChoose }: { label: string; search: string; empty: string; choices: readonly PickerChoice[]; onChoose: (choice: PickerChoice) => void }) {
  const { t } = usePayrollTranslation();
  const listId = useId();
  const [query, setQuery] = useState('');
  const [at, setAt] = useState(0);
  const marked = useRef<HTMLLIElement>(null);
  useEffect(() => {
    void marked.current?.scrollIntoView?.({ block: 'nearest' });
  }, [at]);

  const wanted = normalize(query);
  const found = choices.filter(({ name, sign, also }) => normalize(`${name} ${also ?? ''}`).includes(wanted) || (sign !== undefined && sign === query.trim()));
  const active = Math.min(at, found.length - 1);

  function onKeyDown(event: KeyboardEvent) {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (found.length > 0) setAt((active + (event.key === 'ArrowDown' ? 1 : -1) + found.length) % found.length);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      if (found[active]) onChoose(found[active]);
    }
  }

  return (
    <>
      <div className="relative">
        <SearchIcon className="pointer-events-none absolute inset-y-0 start-3 my-auto size-4.5" aria-hidden="true" />
        <Input
          type="search"
          role="combobox"
          autoComplete="off"
          aria-label={search}
          aria-autocomplete="list"
          aria-expanded="true"
          aria-controls={listId}
          aria-activedescendant={found[active] ? `${listId}-${active}` : undefined}
          placeholder={t('formula.search')}
          className="ps-10 max-md:h-11"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setAt(0);
          }}
          onKeyDown={onKeyDown}
        />
      </div>
      <ul id={listId} role="listbox" aria-label={label} className="mt-1.5 max-h-56 overflow-y-auto">
        {found.map((choice, index) => (
          // The keyboard works from the search box (`aria-activedescendant`).
          <li
            key={choice.key}
            ref={index === active ? marked : undefined}
            id={`${listId}-${index}`}
            role="option"
            aria-selected={index === active}
            className={cn('flex min-h-9 cursor-pointer items-center gap-2.5 rounded-input px-2 py-1.5 hover:bg-accent max-md:min-h-11', index === active ? 'bg-accent ring-2 ring-ring ring-inset' : undefined)}
            onClick={() => onChoose(choice)}
          >
            {choice.sign ? (
              <span aria-hidden="true" className="w-4 text-center font-semibold">
                {choice.sign}
              </span>
            ) : null}
            <span className="min-w-0 grow wrap-anywhere">
              <bdi>{choice.name}</bdi>
              {choice.about ? <span className="block text-xs text-muted-foreground">{choice.about}</span> : null}
            </span>
          </li>
        ))}
      </ul>
      {found.length === 0 ? (
        <p role="status" className="px-2 py-2 text-muted-foreground">
          {empty}
        </p>
      ) : null}
    </>
  );
}
