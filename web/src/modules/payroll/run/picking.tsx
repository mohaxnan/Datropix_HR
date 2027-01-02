import type { ReactNode } from 'react';
import { cn } from '@/lib/utils';
import type { EntryKind } from '../payrollTypes';
import { type Chosen, PickBox, SelectionBar } from '../RunSelection';
import { usePayrollTranslation } from '../usePayrollTranslation';

// Ticking employees in the table of a run, before and after its calculation.

/** The ticked employees, as both tables use them. */
export interface Picking {
  chosen: Chosen;
  onChosen: (next: Chosen) => void;
  onAddMany: ((kind: EntryKind) => void) | null;
  /** Ends the choosing: the boxes go, and so does what was ticked. Null = nobody is choosing: there are no boxes. */
  onEnd: (() => void) | null;
}

export type Person = { id: string; name: string };

/** Ticks or unticks people; the ones the search hides keep their tick. */
export function withPeople(chosen: Chosen, people: readonly Person[], on: boolean): Chosen {
  const next = new Map(chosen);
  for (const { id, name } of people) {
    if (on) next.set(id, name);
    else next.delete(id);
  }
  return next;
}

/** The head of the employee column: its name and the box for everybody shown. */
export function PickAll({ shown, picking, children }: { shown: readonly Person[]; picking: Picking; children?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const ticked = shown.filter(({ id }) => picking.chosen.has(id)).length;
  if (!picking.onEnd) return children ?? t('col.employee');
  return (
    <span className="flex items-center gap-1">
      <PickBox
        label={t('pick.all', { n: shown.length })}
        checked={shown.length > 0 && ticked === shown.length}
        some={ticked > 0}
        onChange={(on) => picking.onChosen(withPeople(picking.chosen, shown, on))}
      />
      {children ?? t('col.employee')}
    </span>
  );
}

/** The box and the name in the first cell of a row. */
export function PickOne({ person, picking, avatar, children }: { person: Person; picking: Picking; /** The full table: one line, `true` with the first letter of the name beside it. */ avatar?: boolean; children: ReactNode }) {
  const { t } = usePayrollTranslation();
  return (
    <div className={cn('flex gap-1', avatar === undefined ? 'items-start' : 'items-center')}>
      {picking.onEnd ? (
        <PickBox
          label={t('pick.one', { name: person.name })}
          checked={picking.chosen.has(person.id)}
          onChange={(on) => picking.onChosen(withPeople(picking.chosen, [person], on))}
        />
      ) : null}
      {avatar ? (
        <span className="me-1.5 flex size-9 shrink-0 items-center justify-center rounded-badge bg-chip-neutral text-sm font-normal text-foreground" aria-hidden="true">
          {[...person.name.trim()][0]}
        </span>
      ) : null}
      <div className="min-w-0">{children}</div>
    </div>
  );
}

/** The name in a row opens the employee's panel; the payslip and the file are linked there. */
export function PersonButton({ name, onOpen, id, quiet = false }: { name: string; onOpen: () => void; /** Greyed: the run does not pay him. */ quiet?: boolean; /** For the row's ⋮, which takes the name as its description. */ id?: string }) {
  return (
    <button
      id={id}
      type="button"
      data-person-button=""
      aria-haspopup="dialog"
      className={cn('cursor-pointer rounded-input text-start font-semibold underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring max-md:min-h-11', quiet && 'text-muted-foreground')}
      onClick={onOpen}
    >
      {name}
    </button>
  );
}

/** The bar of the ticked people, with the words of this page. */
export function PickBar({ picking, onScreen, ...bar }: { picking: Picking; /** The rows on screen: of one page, where there are pages. */ onScreen: readonly Person[]; printing?: boolean; onPrint?: () => void; children?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const { chosen, onEnd, onAddMany } = picking;
  if (!onEnd) return null;
  const hidden = chosen.size - onScreen.filter(({ id }) => chosen.has(id)).length;
  return (
    <SelectionBar
      {...bar}
      chosen={chosen}
      hidden={hidden}
      hiddenText={t('runPage.pick.hidden', { count: hidden })}
      emptyText={t('runPage.pick.how')}
      clearLabel={t('runPage.pick.end')}
      onClear={onEnd}
      onAdd={onAddMany}
    />
  );
}
