import type { Schemas } from '@datropix/api-client';
import { CheckIcon, ChevronDownIcon, SearchIcon, UserIcon } from 'lucide-react';
import { Popover } from 'radix-ui';
import { type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Input, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { readAllPages } from '@/lib/apiPages';
import { useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { shortRef } from '@/modules/approvals/approvalsForms';
import { Ltr, usePick } from '@/modules/approvals/approvalsUi';
import { normalize } from '@/modules/settings/settingsSearch';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { payGroupsApi } from './payGroupsApi';
import type { Person } from './teamModel';

/** Who can be an approver or a manager of the group: everybody who may sign in; read once for all rows of the page. */
export function useMembers(groupId: string) {
  const client = useApiClient();
  return useApiLoad(async () => {
    const read = await readAllPages<Schemas['PayGroupCandidate'] & { id: string }>(async (cursor) => {
      const { data, error, response } = await payGroupsApi.candidates(client, groupId, cursor);
      return { error, response, data: data ? { page: data.page, items: data.items.map((one) => ({ ...one, id: one.membership_id })) } : undefined };
    });
    return { ...read, data: read.data?.map(({ id, employee, active, can_decide: decides }): Person => ({ id, employee, active, canDecide: decides !== false })) };
  }, [client, groupId]);
}
export type Members = ReturnType<typeof useMembers>;

/** His name; a short reference for a user without an employee record. */
export function usePersonName() {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  return ({ id, employee }: Pick<Person, 'id' | 'employee'>): string => (employee ? pick(employee.full_name_ar, employee.full_name_en) : t('paySettings.team.noRecord', { ref: shortRef(id) }));
}

/** The first letter of the name in a circle; a figure where there is no name. The server sends no photo with a person. */
export function PersonAvatar({ name }: { name: string | null }) {
  return (
    <span className="flex size-7.5 shrink-0 items-center justify-center rounded-badge bg-chip-neutral text-control text-foreground" aria-hidden="true">
      {name ? [...name.trim()][0] : <UserIcon className="size-4" />}
    </span>
  );
}

/** Chooses one person of the company in a list with a search. `taken`: who is in another row already. */
export function PersonSelect({
  value,
  label,
  members,
  taken,
  decides = false,
  disabled = false,
  error,
  errorId,
  startOpen = false,
  onChange,
}: {
  value: Person;
  /** What the choice is for, e.g. "Approver 2". */
  label: string;
  members: Members;
  taken: ReadonlySet<string>;
  /** He is to decide on requests: who may not open them is shown with the reason, and cannot be chosen. */
  decides?: boolean;
  disabled?: boolean;
  error: boolean;
  errorId: string;
  /** A new row asks for its person at once. */
  startOpen?: boolean;
  onChange: (person: Person) => void;
}) {
  const { t } = usePayrollTranslation();
  const nameOf = usePersonName();
  const [open, setOpen] = useState(startOpen);
  const name = value.id ? nameOf(value) : null;
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger
        type="button"
        disabled={disabled}
        aria-label={`${label}: ${name ?? t('paySettings.team.choosePerson')}`}
        aria-invalid={error || undefined}
        aria-describedby={error ? errorId : undefined}
        className={cn(controlClasses, 'flex h-auto min-h-11 items-center gap-2.5 border-border py-1.5 text-start')}
      >
        <PersonAvatar name={value.employee ? name : null} />
        <span className={cn('min-w-0 grow truncate', name ? undefined : 'text-muted-foreground')}>{name ?? t('paySettings.team.choosePerson')}</span>
        <ChevronDownIcon className="size-4.5 shrink-0" aria-hidden="true" />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          data-theme-scope="payroll"
          align="start"
          sideOffset={4}
          collisionPadding={12}
          aria-label={label}
          className="z-40 w-(--radix-popover-trigger-width) min-w-64 rounded-card border border-border bg-popover p-2 text-sm text-popover-foreground shadow-lg outline-none"
        >
          <PersonList
            value={value.id}
            label={label}
            members={members}
            taken={taken}
            decides={decides}
            onChoose={(person) => {
              setOpen(false);
              onChange(person);
            }}
          />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

function PersonList({ value, label, members, taken, decides, onChoose }: { value: string; label: string; members: Members; taken: ReadonlySet<string>; decides: boolean; onChoose: (person: Person) => void }) {
  const { t } = usePayrollTranslation();
  const nameOf = usePersonName();
  const listId = useId();
  const [query, setQuery] = useState('');
  const [at, setAt] = useState(0);
  const marked = useRef<HTMLLIElement>(null);
  const { state, reload } = members;

  // Braces: a new browser answers with a promise, which is no cleanup of an effect.
  useEffect(() => {
    void marked.current?.scrollIntoView?.({ block: 'nearest' });
  }, [at]);

  if (state.status === 'loading') {
    return (
      <p role="status" className="px-2 py-3 text-muted-foreground">
        {t('paySettings.team.loading')}
      </p>
    );
  }
  if (state.status === 'failed') {
    return (
      <div role="alert" className="flex flex-col items-start gap-2 px-2 py-3">
        <p>{t('paySettings.team.listFailed')}</p>
        <Button type="button" variant="outline" className="max-md:h-11" onClick={reload}>
          {t('landing.retry')}
        </Button>
      </div>
    );
  }
  const wanted = normalize(query);
  const found = state.data
    .filter((person) => person.id === value || !taken.has(person.id))
    .map((person) => ({ person, name: nameOf(person), code: person.employee?.employee_code ?? '' }))
    .filter(({ name, code, person }) => normalize(`${name} ${code} ${person.employee?.full_name_ar ?? ''} ${person.employee?.full_name_en ?? ''}`).includes(wanted))
    .sort((a, b) => a.name.localeCompare(b.name));
  const active = Math.min(at, found.length - 1);
  const closed = (person: Person) => decides && !person.canDecide;

  function onKeyDown(event: KeyboardEvent) {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (found.length > 0) setAt((active + (event.key === 'ArrowDown' ? 1 : -1) + found.length) % found.length);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      if (found[active] && !closed(found[active].person)) onChoose(found[active].person);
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
          aria-label={t('paySettings.team.search', { label })}
          aria-autocomplete="list"
          aria-expanded="true"
          aria-controls={listId}
          aria-activedescendant={found[active] ? `${listId}-${active}` : undefined}
          placeholder={t('paySettings.people.search')}
          className="ps-10"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setAt(0);
          }}
          onKeyDown={onKeyDown}
        />
      </div>
      <ul id={listId} role="listbox" aria-label={label} className="mt-1.5 max-h-64 overflow-y-auto">
        {found.map(({ person, name, code }, index) => (
          // The keyboard works from the search box (`aria-activedescendant`).
          <li
            key={person.id}
            ref={index === active ? marked : undefined}
            id={`${listId}-${index}`}
            role="option"
            aria-selected={person.id === value}
            aria-disabled={closed(person) || undefined}
            className={cn('flex min-h-11 items-center gap-2.5 rounded-input px-2 py-1.5', closed(person) ? 'cursor-default' : 'cursor-pointer hover:bg-accent', index === active ? 'bg-accent ring-2 ring-ring ring-inset' : undefined)}
            onClick={() => (closed(person) ? undefined : onChoose(person))}
          >
            <PersonAvatar name={person.employee ? name : null} />
            <span className="min-w-0 grow">
              <span className="block wrap-anywhere">{name}</span>
              {code ? (
                <span className="block text-control text-muted-foreground">
                  <Ltr>{code}</Ltr>
                </span>
              ) : null}
              {closed(person) ? <span className="block text-xs text-warning-fg">{t('paySettings.team.err.cannotDecide')}</span> : null}
            </span>
            {person.id === value ? <CheckIcon className="size-4 shrink-0" aria-hidden="true" /> : null}
          </li>
        ))}
      </ul>
      {found.length === 0 ? (
        <p role="status" className="px-2 py-2">
          {t(wanted ? 'paySettings.people.noMatch' : 'paySettings.team.nobodyLeft')}
        </p>
      ) : null}
      <p className="border-t border-border px-2 pt-2 text-control text-muted-foreground">{t('paySettings.team.accountsOnly')}</p>
    </>
  );
}
