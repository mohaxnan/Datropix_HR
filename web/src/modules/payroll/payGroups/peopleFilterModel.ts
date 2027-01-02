import { type FactFilters, NON_SAUDI, NOT_RECORDED } from '../tableView';

// Whom the list of a pay group's people shows (T-0280 S6b): the server filters, by the record of today.

/** What the server filters by, in the order of the panel. */
export const PEOPLE_FACTS = ['businessUnit', 'department', 'nationality', 'location', 'employmentKind', 'insurance', 'payment'] as const;
export type PeopleFact = (typeof PEOPLE_FACTS)[number];
export type PeopleFilters = FactFilters<PeopleFact>;

/** As many values of one fact as the server takes. */
export const MOST_VALUES = 100;
export const EMPLOYMENT_KINDS = ['FULL_TIME', 'PART_TIME'] as const;
export const INSURANCE = ['REGISTERED', 'NOT_REGISTERED'] as const;
export const PAYMENT_METHODS = ['BANK_TRANSFER', 'NO_BANK_ACCOUNT', 'CASH'] as const;
export { NON_SAUDI, NOT_RECORDED };

const PARAMETER = {
  businessUnit: 'business_unit_id',
  department: 'org_unit_id',
  nationality: 'nationality',
  location: 'work_location_id',
  employmentKind: 'employment_type',
  insurance: 'insurance',
  payment: 'payment_method',
} as const satisfies Record<PeopleFact, string>;
export type PeopleQuery = Partial<Record<(typeof PARAMETER)[PeopleFact], string>>;

/** The filters as the address of the list takes them: one of the values of each fact is enough, and every fact counts. */
export function peopleQuery(filters: PeopleFilters): PeopleQuery {
  return Object.fromEntries(PEOPLE_FACTS.flatMap((fact) => (filters[fact]?.length ? [[PARAMETER[fact], filters[fact].join(',')]] : [])));
}

/** Two of the same name are told apart by what they stand under, where that has another name. */
export function unitLabels(units: ReadonlyArray<{ id: string; parent_id: string | null; name: string }>): Map<string, string> {
  const byId = new Map(units.map((unit) => [unit.id, unit]));
  const times = new Map<string, number>();
  for (const { name } of units) times.set(name, (times.get(name) ?? 0) + 1);
  return new Map(
    units.map(({ id, parent_id, name }) => {
      const above = parent_id ? byId.get(parent_id)?.name : undefined;
      return [id, (times.get(name) ?? 0) > 1 && above ? `${name} · ${above}` : name];
    }),
  );
}
