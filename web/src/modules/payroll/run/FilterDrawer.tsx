import { type ReactNode, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/field';
import type { FilterCheck } from '../RunTableView';
import { FILTER_FACTS, type FactFilters, type FilterFact, type FilterOption } from '../tableView';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { CheckRow, DrawerSection } from './drawerParts';
import { SideDrawer } from './SideDrawer';

type NamedFact = FilterFact | 'businessUnit' | 'insurance';

/**
 * Whom the table, or the figures above it (`title`, `about`), show (T-0278 S4): of one fact any of the ticked values is enough, and everything ticked counts
 * together. It is about all people of the run, not one page of them, and nothing changes before it is applied.
 */
export function FilterDrawer<Fact extends NamedFact = FilterFact>({
  title,
  about,
  note,
  facts = FILTER_FACTS as readonly string[] as readonly Fact[],
  folded = false,
  filters,
  options,
  limit,
  onFilters,
  checks = [],
  onClose,
}: {
  title?: string;
  about?: string;
  /** Above the parts: what became of their choices. */
  note?: ReactNode;
  /** The parts in their order, each named by `facts.*`; one without choices is not shown. */
  facts?: readonly Fact[];
  /** For parts with many choices: only one that holds a choice starts open. */
  folded?: boolean;
  filters: FactFilters<Fact>;
  options: Partial<Record<Fact, readonly FilterOption[]>>;
  /** As many values of one fact as can be asked for; a choice may hold several, with a comma between them. */
  limit?: number;
  onFilters: (next: FactFilters<Fact>) => void;
  checks?: readonly FilterCheck[];
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const nameOf = (fact: NamedFact) => t(`facts.${fact}`);
  const [wanted, setWanted] = useState(filters);
  const [on, setOn] = useState<ReadonlySet<string>>(() => new Set(checks.filter((check) => check.on).map(({ name }) => name)));
  const apply = (next: FactFilters<Fact>, ticked: ReadonlySet<string>) => {
    onFilters(next);
    for (const check of checks) if (check.on !== ticked.has(check.name)) check.set(ticked.has(check.name));
    onClose();
  };
  const tick = (fact: Fact, value: string, ticked: boolean) =>
    setWanted((prev) => ({ ...prev, [fact]: ticked ? [...(prev[fact] ?? []), value] : (prev[fact] ?? []).filter((one) => one !== value) }));
  const sizeOf = (value: string) => value.split(',').length;
  const fits = (fact: Fact, value: string) => limit === undefined || (wanted[fact] ?? []).reduce((sum, one) => sum + sizeOf(one), sizeOf(value)) <= limit;
  const isFull = (fact: Fact) => options[fact]?.some(({ value }) => !wanted[fact]?.includes(value) && !fits(fact, value)) ?? false;
  return (
    <SideDrawer
      title={title ?? t('tools.filter.title')}
      description={about}
      onClose={onClose}
      footer={
        <>
          <Button type="button" variant="outline" className="max-md:h-11" onClick={() => apply({}, new Set())}>
            {t('tools.filter.clear')}
          </Button>
          <Button type="button" className="max-md:h-11" onClick={() => apply(wanted, on)}>
            {t('tools.filter.apply')}
          </Button>
        </>
      }
    >
      <div className="border-b border-border pb-3 empty:hidden">
        {checks.map(({ name, label, off }) => (
          <CheckRow
            key={name}
            name={name}
            label={label}
            hint={off}
            fixed={!!off}
            checked={on.has(name)}
            onChange={(ticked) => setOn((prev) => new Set(ticked ? [...prev, name] : [...prev].filter((one) => one !== name)))}
          />
        ))}
      </div>
      {note}
      {facts.map((fact) => {
        const choices = options[fact];
        if (!choices?.length) return null;
        const count = wanted[fact]?.length ?? 0;
        return (
          <DrawerSection key={fact} title={nameOf(fact)} startsOpen={!folded || count > 0} count={folded && count > 0 ? count : undefined}>
            <div role="group" aria-label={nameOf(fact)}>
              {isFull(fact) ? (
                <p role="status" className="text-sm text-muted-foreground">
                  {t('tools.filter.limit', { max: limit })}
                </p>
              ) : null}
              <Choices name={nameOf(fact)} choices={choices} searched={choices.length > LONG_LIST} isTicked={({ value }) => !!filters[fact]?.includes(value) || !!wanted[fact]?.includes(value)}>
                {({ value, label }) => {
                  const checked = wanted[fact]?.includes(value) ?? false;
                  return <CheckRow key={value} name={`filter-${fact}`} label={label} checked={checked} fixed={!checked && !fits(fact, value)} onChange={(ticked) => tick(fact, value, ticked)} />;
                }}
              </Choices>
            </div>
          </DrawerSection>
        );
      })}
    </SideDrawer>
  );
}

/** From this many choices on a search stands over them. */
const LONG_LIST = 12;
/** So many are shown before "show all". */
const FIRST = 10;

function Choices({ name, choices, searched, isTicked, children }: { name: string; choices: readonly FilterOption[]; searched: boolean; /** Chosen when the drawer opened, or now. */ isTicked: (choice: FilterOption) => boolean; children: (choice: FilterOption) => ReactNode }) {
  const { t, i18n } = usePayrollTranslation();
  const [typed, setTyped] = useState('');
  const [all, setAll] = useState(false);
  const needle = typed.trim().toLocaleLowerCase(i18n.language);
  const found = needle ? choices.filter(({ label }) => label.toLocaleLowerCase(i18n.language).includes(needle)) : choices;
  // A chosen value further down is never hidden, and a search looks at them all.
  const cut = searched && !all && !needle;
  return (
    <>
      {searched ? <Input type="search" className="mb-2" aria-label={t('tools.filter.find', { name })} placeholder={t('tools.filter.find', { name })} value={typed} onChange={({ target }) => setTyped(target.value)} /> : null}
      {found.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          {t('tools.filter.findNone')}
        </p>
      ) : null}
      {(cut ? found.filter((choice, index) => index < FIRST || isTicked(choice)) : found).map(children)}
      {searched && !needle ? (
        <Button type="button" variant="ghost" className="mt-1 max-md:h-11" aria-expanded={all} onClick={() => setAll(!all)}>
          {all ? t('tools.filter.showFirst', { n: FIRST }) : t('tools.filter.showAll', { n: choices.length })}
        </Button>
      ) : null}
    </>
  );
}
