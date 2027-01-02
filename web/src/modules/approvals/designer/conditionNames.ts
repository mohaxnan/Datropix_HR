import type { DependencyList } from 'react';
import { useApiClient } from '@/lib/api';
import { type ClientResult, type LoadState, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { disciplineApi } from '@/modules/discipline/disciplineApi';
import { leaveApi } from '@/modules/leave/leaveApi';
import { leaveTypeChoices } from '@/modules/leave/leaveModel';
import { useLeaveTranslation } from '@/modules/leave/useLeaveTranslation';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { groupsApi } from '@/modules/people/groups/groupsApi';
import { jobApi } from '@/modules/people/job/jobApi';
import { peopleApi } from '@/modules/people/peopleApi';
import { approvalsApi } from '../approvalsApi';
import { type ConditionModel, type ConditionRow, conditionModel, listValues, opTakesList, opTakesValue } from '../approvalsForms';
import type { FormField, RequestType } from '../approvalsTypes';
import { usePersonLabel, usePick } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { type ConditionFact, type FactReference, codeNameKey, factKindOf, factNameKey, factsOfForm } from './conditionFacts';
import { CONDITION_TYPES, formatUnits } from './formModel';

export interface ConditionCatalogue {
  status: 'loading' | 'ready' | 'failed';
  /** How `fact.*` names the request type. */
  kind: string;
  facts: readonly ConditionFact[];
  /** The fields of the saved form, with what the catalogue leaves out (decimals). */
  formFields: readonly FormField[];
  /** A name outside the list can be asked about too: the requests of this type carry whatever the sender gives. */
  open: boolean;
  reload: () => void;
}

/** What the conditions of one request type may ask about; `formFields`: read again when the saved form changes. */
export function useConditionCatalogue(type: RequestType, formFields: readonly FormField[]): ConditionCatalogue {
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => approvalsApi.listConditionFacts(client, type.id), [client, type.id, JSON.stringify(formFields)]);
  const shared = { kind: factKindOf(type), formFields, reload };
  return state.status === 'ready'
    ? { ...shared, status: 'ready', facts: state.data.facts, open: state.data.open_request_facts }
    : // Without the list, the form's own fields and a typed name still work.
      { ...shared, status: state.status, facts: factsOfForm(formFields), open: state.status === 'failed' };
}

/** For the words of a stored condition only: it may still ask about a stored field that no request fills in (any more). */
export function withUnusedFields(catalogue: ConditionCatalogue, unused: readonly FormField[]): ConditionCatalogue {
  const extra = factsOfForm(unused.filter((field) => field.key))
    .filter((fact) => !catalogue.facts.some((known) => known.field === fact.field))
    // A kind of field no condition takes today: its value is shown as it was written.
    .map((fact): ConditionFact => (CONDITION_TYPES.has(fact.field_type!) ? fact : { ...fact, value_type: 'TEXT' }));
  return extra.length === 0 ? catalogue : { ...catalogue, facts: [...catalogue.facts, ...extra], formFields: [...catalogue.formFields, ...unused] };
}

export interface NamedItem {
  id: string;
  label: string;
}
export interface NamedList {
  status: LoadState<unknown>['status'];
  items: readonly NamedItem[];
}
export type ConditionNames = Readonly<Record<FactReference, NamedList>>;

const NOTHING = { data: null, response: new Response() };

/** One list, read only when a condition needs it. */
function useList<T>(wanted: boolean, load: () => Promise<ClientResult<{ items: readonly T[] }>>, name: (item: T) => NamedItem, deps: DependencyList): NamedList {
  const { state } = useApiLoad<{ items: readonly T[] } | null>(async () => (wanted ? load() : NOTHING), [...deps, wanted]);
  return { status: state.status, items: state.status === 'ready' ? (state.data?.items ?? []).map(name) : [] };
}

/** The leaves of a condition at any depth, as rows. */
function rowsOf(condition: unknown): ConditionRow[] {
  const model = conditionModel(condition as Record<string, unknown> | null, { lists: true });
  if (model.kind === 'simple') return model.rows;
  return [model.raw.all, model.raw.any].flatMap((items) => (Array.isArray(items) ? items.flatMap(rowsOf) : []));
}

export function rowsOfModel(model: ConditionModel): ConditionRow[] {
  return model.kind === 'simple' ? model.rows : rowsOf(model.raw);
}

/** The names of what `rows` point at; with `all`, every list a new condition can pick from. */
export function useConditionNames({ facts }: ConditionCatalogue, rows: readonly ConditionRow[], { all = false }: { all?: boolean } = {}): ConditionNames {
  const client = useApiClient();
  const pick = usePick();
  const person = usePersonLabel();
  const leaveWords = useLeaveTranslation();
  const named = (item: { id: string; name_ar: string; name_en: string }) => ({ id: item.id, label: pick(item.name_ar, item.name_en) });
  const pointsAt = (fact: ConditionFact, reference: FactReference) => fact.reference === reference;
  const wanted = (reference: FactReference) =>
    facts.some((fact) => pointsAt(fact, reference) && (all || rows.some((row) => row.field === fact.field)));

  const entities = useList(wanted('LEGAL_ENTITY'), () => approvalsApi.listLegalEntities(client), named, [client]);
  const units = useList(wanted('ORG_UNIT'), () => approvalsApi.listOrgUnits(client), named, [client]);
  const places = useList(wanted('WORK_LOCATION'), () => jobApi.listWorkLocations(client), named, [client]);
  const positions = useList(
    wanted('POSITION'),
    () => peopleApi.listPositions(client),
    (position) => ({ id: position.id, label: pick(position.title_ar, position.title_en) }),
    [client],
  );
  const groups = useList(wanted('EMPLOYEE_GROUP'), () => groupsApi.list(client), named, [client]);
  const leaveTypes = useList(
    wanted('LEAVE_TYPE'),
    async () => {
      const { data, ...rest } = await leaveApi.listTypes(client);
      // T-0247: every private type reaches the conditions under one code, so it is one choice.
      const privateWords = { ar: leaveWords.t('common.privateType', { lng: 'ar' }), en: leaveWords.t('common.privateType', { lng: 'en' }) };
      return { ...rest, data: data && { items: leaveTypeChoices(data.items, privateWords) } };
    },
    (choice) => ({ id: choice.code, label: pick(choice.label_ar, choice.label_en) }),
    [client],
  );
  const violations = useList(
    wanted('VIOLATION'),
    () => disciplineApi.listTypes(client),
    (type) => ({ id: type.code, label: pick(type.name_ar, type.name_en) }),
    [client],
  );

  const people = [
    ...new Set(
      rows
        .filter((row) => facts.some((fact) => fact.field === row.field && pointsAt(fact, 'EMPLOYEE')) && opTakesValue(row.op))
        .flatMap((row) => listValues(row.value)),
    ),
  ];
  const directory = useVisibleEmployees();
  const listed = directory.state.status === 'ready' ? directory.state.data.items : [];
  // The list holds one page of a large company: who is named and not on it is read by himself.
  const missing = directory.state.status === 'loading' ? [] : people.filter((id) => !listed.some((employee) => employee.id === id));
  const others = useApiLoad(async () => {
    const answers = await Promise.all(missing.map((id) => peopleApi.getEmployee(client, id)));
    return { data: answers.flatMap(({ data }) => (data ? [data] : [])), response: new Response() };
  }, [client, missing.join()]);

  return {
    LEGAL_ENTITY: entities,
    ORG_UNIT: units,
    WORK_LOCATION: places,
    POSITION: positions,
    EMPLOYEE_GROUP: groups,
    LEAVE_TYPE: leaveTypes,
    VIOLATION: violations,
    EMPLOYEE: {
      status: directory.state.status === 'loading' || others.state.status === 'loading' ? 'loading' : 'ready',
      items: [...listed, ...(others.state.status === 'ready' ? others.state.data : [])].map((employee) => ({ id: employee.id, label: person(employee) })),
    },
    LOAN: { status: 'ready', items: [] },
  };
}

/** One condition in words: the fact, how it is compared, and with what. */
export interface RowWords {
  name: string;
  op: string;
  value: string;
}

export function useConditionWords(catalogue: ConditionCatalogue, names: ConditionNames) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const { civil } = useDateFormatters();

  const factOf = (row: Pick<ConditionRow, 'field'>) => catalogue.facts.find((fact) => fact.field === row.field) ?? null;

  function factName(fact: ConditionFact): string {
    const key = factNameKey(catalogue.kind, fact);
    if (key) return t(key);
    return fact.label_ar || fact.label_en ? pick(fact.label_ar ?? '', fact.label_en ?? '') : t('rd.cond.other_fact');
  }

  function choiceName(fact: ConditionFact, code: string): string {
    const option = fact.options.find((candidate) => candidate.code === code);
    if (option?.label_ar || option?.label_en) return pick(option.label_ar ?? '', option.label_en ?? '');
    const key = codeNameKey(catalogue.kind, fact, code);
    return key ? t(key) : code;
  }

  function oneValue(fact: ConditionFact, value: string): string {
    const number = /^-?\d+$/.test(value) ? Number(value) : null;
    switch (fact.value_type) {
      case 'AMOUNT':
        return number === null ? value : t('rd.answer.amount_value', { amount: formatUnits(number, 2, true) });
      case 'SHARE_BP':
        return number === null ? value : `${formatUnits(number, 2)}%`;
      case 'NUMBER': {
        const decimals = catalogue.formFields.find((field) => `request.${field.key}` === fact.field)?.decimals ?? 0;
        return number === null ? value : formatUnits(number, decimals, true);
      }
      case 'YES_NO':
        return value === 'true' ? t('rd.answer.yes') : value === 'false' ? t('rd.answer.no') : value;
      case 'CODE':
        return choiceName(fact, value);
      case 'DATE':
        return /^\d{4}-\d{2}-\d{2}$/.test(value) ? civil(value) : value;
      case 'REFERENCE':
      case 'REFERENCE_LIST': {
        const list = fact.reference ? names[fact.reference] : null;
        const found = list?.items.find((item) => item.id === value);
        if (found) return found.label;
        if (list?.status === 'loading') return '…';
        return t(list?.status === 'failed' || fact.reference === 'EMPLOYEE' ? 'rd.cond.name_hidden' : 'rd.cond.gone');
      }
      default:
        return value;
    }
  }

  function words(row: ConditionRow): RowWords {
    const fact = factOf(row);
    const values = !opTakesValue(row.op) ? [] : opTakesList(row.op) ? listValues(row.value) : [row.value];
    return {
      // A fact the catalogue does not list (any more) has only the name it was typed with.
      name: !fact ? row.field : fact.field_type ? t('rd.paths.form_field', { label: factName(fact) }) : factName(fact),
      op: t(`chains.op.${row.op}`),
      value: values.map((value) => (fact ? oneValue(fact, value) : value)).join(t('rd.cond.or_value')),
    };
  }

  const text = (row: ConditionRow) => {
    const { name, op, value } = words(row);
    return [name, op, value].filter(Boolean).join(' ');
  };

  /** A nested condition, in words: the groups inside it stand in brackets. */
  function nested(condition: unknown, inner: boolean): string {
    const model = conditionModel(condition as Record<string, unknown> | null, { lists: true });
    if (model.kind === 'simple') {
      const joined = model.rows.map(text).join(t(`rd.cond.join.${model.join}`));
      return inner && model.rows.length > 1 ? `(${joined})` : joined;
    }
    const join = Array.isArray(model.raw.any) ? 'any' : 'all';
    const items = model.raw[join];
    if (!Array.isArray(items)) return t('rd.cond.unreadable');
    const joined = items.map((item) => nested(item, true)).join(t(`rd.cond.join.${join}`));
    return inner ? `(${joined})` : joined;
  }

  function sentence(condition: unknown): string {
    const model = conditionModel(condition as Record<string, unknown> | null, { lists: true });
    if (model.kind === 'complex') return t('rd.cond.nested', { conditions: nested(condition, false) });
    if (model.rows.length === 0) return t('chains.noCondition');
    return t(model.join === 'all' ? 'chains.sentenceAll' : 'chains.sentenceAny', { conditions: model.rows.map(text).join(t('rd.cond.separator')) });
  }

  return { factOf, factName, choiceName, words, sentence };
}
