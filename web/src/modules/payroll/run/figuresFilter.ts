import type { PayslipEmployee } from '../payrollTypes';
import type { SummaryQuery } from '../RunSummary';
import { type FilterFact, type FilterOption, type FilterOptions, type Filters, NOT_RECORDED, filterKey, filterOptions } from '../tableView';
import { sendsFact } from '../runSelectionModel';

/** The facts the server adds the figures up by (T-0280 S5); it has none for the bank. */
const PARAMS = { payment: 'payment', nationality: 'nationality', location: 'location_id', department: 'department_id', jobTitle: 'job_title_id', employmentKind: 'employment_kind' } as const satisfies Partial<Record<FilterFact, keyof SummaryQuery>>;
type FigureFact = keyof typeof PARAMS;
const FACTS = Object.keys(PARAMS) as FigureFact[];

/** As many values of one fact as the server takes; a choice that stands for two ids counts as two. */
export const MAX_VALUES = 100;

/** What the server knows by an id and not by its name. */
const ID = { location: 'work_location_id', department: 'org_unit_id', jobTitle: 'job_title_id' } as const;
const isNamed = (fact: FigureFact): fact is keyof typeof ID => fact in ID;

/** The choices of each fact: two departments with the same names are one choice, as in the table, and stand for both ids. */
export function figureOptions(
  people: ReadonlyMap<string, PayslipEmployee>,
  label: (person: PayslipEmployee, fact: FigureFact) => string | null,
  words: { notRecorded: string; nonSaudi: string },
  locale: string,
): FilterOptions {
  const all = [...people.values()];
  return Object.fromEntries(
    FACTS.flatMap((fact): Array<[FigureFact, FilterOption[]]> => {
      if (!sendsFact(all, fact)) return [];
      const options = filterOptions(all, fact, (person) => label(person, fact), words, locale);
      if (!isNamed(fact)) {
        // Nobody can be asked for by a kind of employment he does not have.
        return [[fact, fact === 'employmentKind' ? options.filter(({ value }) => value !== NOT_RECORDED) : options]];
      }
      const ids = new Map<string, Set<string>>();
      for (const person of all) {
        // An older server sends no ids: it cannot be asked.
        if (person[ID[fact]] === undefined) return [];
        const key = filterKey(person, fact);
        ids.set(key, (ids.get(key) ?? new Set()).add(person[ID[fact]] ?? NOT_RECORDED));
      }
      return [[fact, options.map(({ value, label: text }) => ({ value: [...ids.get(value)!].sort().join(), label: text }))]];
    }),
  );
}

export const queryOf = (filters: Filters): SummaryQuery => Object.fromEntries(FACTS.flatMap((fact) => (filters[fact]?.length ? [[PARAMS[fact], filters[fact].join()]] : [])));

/** What is chosen, in words: one line for each fact. */
export const chosenText = (filters: Filters, options: FilterOptions, title: (fact: FigureFact) => string, comma: string): string[] =>
  FACTS.flatMap((fact) => (filters[fact]?.length ? [`${title(fact)}: ${filters[fact].map((value) => options[fact]?.find((option) => option.value === value)?.label ?? value).join(comma)}`] : []));
