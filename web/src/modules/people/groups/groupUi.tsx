import { XIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { DISCIPLINE_PATHS } from '@/modules/discipline/paths';
import { Ltr, useBilingual } from '../peopleUi';
import { usePeopleSearch } from '../usePeopleSearch';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { TIME_PATHS } from '@/modules/time/paths';
import type { GroupUse } from './groupsApi';

/** The screen that holds the setting a use names (`id` is the request type for the first two kinds). */
export function hrefOfUse(use: GroupUse): string {
  switch (use.kind) {
    case 'REQUEST_TYPE_AUDIENCE':
      return APPROVALS_PATHS.type(use.id, 'audience');
    case 'APPROVAL_PATH_CONDITION':
      return APPROVALS_PATHS.type(use.id, 'paths');
    case 'LEAVE_TYPE_AUDIENCE':
      return '/admin/leave';
    case 'TIME_POLICY_TARGET':
      if (use.code === 'PUNCH_LOCATION') return TIME_PATHS.punchPlaces('policies');
      return use.code === 'EXCUSE' || use.code === 'PUNCH_CORRECTION' ? `${TIME_PATHS.policies}?kind=${use.code}` : TIME_PATHS.policies;
    case 'VIOLATION_RULE_AUDIENCE':
      return DISCIPLINE_PATHS.table;
  }
}

/** Where a group is named; each line opens the screen where the group can be taken out. */
export function GroupUsesList({ uses }: { uses: readonly GroupUse[] }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  return (
    <ul className="flex list-inside list-disc flex-col gap-1">
      {uses.map((use) => (
        <li key={`${use.kind}-${use.id}`}>
          {t(`groups.uses.kind.${use.kind}`)}:{' '}
          <Link href={hrefOfUse(use)} className="font-medium underline underline-offset-4">
            {pick(use.name_ar, use.name_en)}
          </Link>
          {use.code && use.kind !== 'TIME_POLICY_TARGET' ? (
            <>
              {' '}
              <Ltr>({use.code})</Ltr>
            </>
          ) : null}
        </li>
      ))}
    </ul>
  );
}

export interface ChoiceOption {
  id: string;
  label: string;
}

/**
 * The chosen things as removable chips, and a list to add one more. An id no list knows (deleted, or out
 * of the reader's reach) keeps a chip of its own so it can still be removed.
 */
export function ChipPicker({
  label,
  name,
  ids,
  options,
  error,
  hint,
  max,
  unknownLabel,
  onChange,
  search,
  wrongIds,
}: {
  label: string;
  name: string;
  ids: readonly string[];
  options: readonly ChoiceOption[];
  error?: string;
  hint?: string;
  max?: number;
  unknownLabel: string;
  onChange: (ids: string[]) => void;
  /** A search box above the list (people). */
  search?: ReactNode;
  /** Chosen ones the server refused: marked among the others. */
  wrongIds?: readonly string[];
}) {
  const { t } = usePeopleTranslation();
  const [choice, setChoice] = useState('');
  const labelOf = (id: string) => options.find((option) => option.id === id)?.label ?? unknownLabel;
  const free = options.filter((option) => !ids.includes(option.id));
  const full = max !== undefined && ids.length >= max;
  return (
    <div className="flex flex-col gap-2">
      {ids.length > 0 ? (
        <ul aria-label={t('groups.chosen', { label })} className="flex flex-wrap gap-2">
          {ids.map((id) => (
            <li key={id} className={cn('inline-flex items-center gap-1 rounded-badge border bg-card ps-2 text-sm', wrongIds?.includes(id) ? 'border-danger-border text-danger-fg' : 'border-border')}>
              {labelOf(id)}
              <Button type="button" size="icon" variant="ghost" aria-label={t('groups.remove', { name: labelOf(id) })} onClick={() => onChange(ids.filter((value) => value !== id))}>
                <XIcon aria-hidden="true" />
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      {search}
      <div className="flex flex-wrap items-end gap-2">
        <Field className="min-w-0 flex-1" label={label} hint={full ? t('groups.full', { n: max }) : hint} error={error}>
          {(control) => (
            <Select
              {...control}
              name={name}
              value={choice}
              disabled={full}
              onChange={(event) => {
                const id = event.target.value;
                if (!id) return;
                onChange([...ids, id]);
                setChoice('');
              }}
            >
              <option value="">{t('groups.choose')}</option>
              {free.map((option) => (
                <option key={option.id} value={option.id}>
                  {option.label}
                </option>
              ))}
            </Select>
          )}
        </Field>
      </div>
    </div>
  );
}

/** `ChipPicker` over the active employees, with a search box when the company is large. */
export function PeoplePicker(props: Omit<Parameters<typeof ChipPicker>[0], 'options' | 'search' | 'unknownLabel'> & {
  known: ReadonlyMap<string, string>;
  /** Somebody who may not be offered here (the main manager beside the others). */
  without?: string;
}) {
  const { t } = usePeopleTranslation();
  const search = usePeopleSearch();
  const options = search.options.filter((option) => option.value !== props.without).map((option) => ({ id: option.value, label: option.label }));
  // People named before (from the saved group) keep their names even when the search list does not hold them.
  const all = [...options, ...[...props.known].filter(([id]) => id !== props.without && !options.some((option) => option.id === id)).map(([id, label]) => ({ id, label }))];
  return (
    <ChipPicker
      {...props}
      options={all}
      unknownLabel={t('groups.unknownPerson')}
      search={
        search.many ? (
          <Field label={t('groups.findPerson')} hint={search.truncated ? t('job.change.tooMany') : undefined}>
            {(control) => <Input {...control} type="search" autoComplete="off" value={search.typed} onChange={(event) => search.setTyped(event.target.value)} />}
          </Field>
        ) : null
      }
    />
  );
}
