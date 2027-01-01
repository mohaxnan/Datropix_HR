import type { ApiClient } from '@datropix/api-client';
import { useEffect, useMemo, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { type FormulaPart, type FormulaProblem, type FormulaProblemCode, type FormulaWords, type Vocabulary, problemsOf, sameParts } from '../../formula/formulaModel';
import { payrollApi } from '../../payrollApi';
import type { PayItem, PayItemSetting, PayItemSettingInput } from '../../payrollTypes';

// How a pay item is worked out, for the company and for each pay group (T-0280 S3, server: `payroll::item_settings`).

/** `AS_COMPANY`: a pay group states nothing and follows the company. Empty: nothing is chosen yet. */
export type Way = '' | 'AS_COMPANY' | PayItemSetting['calculation'];
export interface Choice {
  way: Way;
  /** Kept while another way is chosen, so that changing one's mind loses nothing. */
  parts: readonly FormulaPart[];
}

/** The scope of the whole company; any other is the id of a pay group. */
export const WHOLE_COMPANY = '';

interface Scope {
  status: 'loading' | 'failed' | 'ready';
  failure?: ApiFailure;
  /** As the server has it; null for an item that is not saved yet. */
  setting: PayItemSetting | null;
  choice: Choice;
}

/** What the server said about exactly these parts. */
interface Answer {
  key: string;
  problems: FormulaProblem[];
  failed?: boolean;
}

export type ValueOutcome =
  | { kind: 'saved'; item: PayItem; changed: boolean }
  /** The problem stands at the field. */
  | { kind: 'atField' }
  | { kind: 'stale' | 'notSaved' | 'unknown' }
  | { kind: 'refused'; failure: ApiFailure };

const CHECK_AFTER_MS = 600;

const choiceOf = (setting: PayItemSetting): Choice => ({
  way: setting.pay_group_id && setting.calculation_inherited ? 'AS_COMPANY' : setting.calculation,
  parts: setting.pay_group_id && setting.calculation_inherited ? [] : (setting.formula?.parts ?? []),
});

/** Saving it would change something: a formula that is not used does not count. */
const differs = (now: Choice, saved: Choice) => now.way !== saved.way || (now.way === 'FORMULA' && !sameParts(now.parts, saved.parts));

/** What is stated after the change; the switch and the way of paying stay as they are. */
function inputOf(setting: PayItemSetting, { way, parts }: Choice): PayItemSettingInput {
  return {
    expected_version: setting.version,
    ...(setting.pay_group_id ? {} : { enabled: setting.enabled }),
    payment_way: setting.payment_way_inherited ? null : setting.payment_way,
    calculation: way === 'AS_COMPANY' || way === '' ? null : way,
    formula: way === 'FORMULA' ? [...parts] : null,
  };
}

/** The refusal of a formula as its problems; empty when it is about something else. `named`: items and pay groups by their code. */
function refusedFormula({ details }: ApiFailure, named: (code: string) => string | undefined): FormulaProblem[] {
  const after = (prefix: string) => details.flatMap(({ field, code }) => (field.startsWith(prefix) ? [named(field.slice(prefix.length)) ?? named(code)] : [])).filter((name) => name !== undefined);
  return details.flatMap(({ field, code }): FormulaProblem[] => {
    const place = /^formula(?:\.(\d+))?$/.exec(field);
    if (!place) return [];
    const problem: FormulaProblem = { code: code as FormulaProblemCode, at: place[1] === undefined ? null : Number(place[1]) };
    return [code === 'CIRCLE' ? { ...problem, names: after('circle:') } : problem];
  });
}

/**
 * The words of a formula. A new allowance has none of its own yet: those of another one are the same but for that one itself,
 * which its own formula does not offer.
 */
function useFormulaWords(item: PayItem | null, items: readonly PayItem[]) {
  const client = useApiClient();
  const [other] = useState(() => items.find(({ source, joined_into }) => source !== 'CONTRACT' && !joined_into));
  const from = item ?? other;
  return useApiLoad<FormulaWords>(async () => {
    const answer = await payrollApi.formulaWords(client, 'ALLOWANCE', from?.code ?? '');
    if (!answer.data || item || !from || from.stopped_at) return answer;
    return { ...answer, data: { ...answer.data, items: [...answer.data.items, { code: from.code, name_ar: from.name_ar, name_en: from.name_en ?? from.name_ar }] } };
  }, [client, item?.code, from?.code]);
}

export function useItemValue(item: PayItem | null, items: readonly PayItem[]) {
  const client = useApiClient();
  const { state: words, reload: reloadWords } = useFormulaWords(item, items);
  const [scope, setScope] = useState(WHOLE_COMPANY);
  const [scopes, setScopes] = useState<Record<string, Scope>>(() => ({
    [WHOLE_COMPANY]: { status: item ? 'loading' : 'ready', setting: null, choice: { way: '', parts: [] } },
  }));
  const [answer, setAnswer] = useState<Answer | null>(null);
  /** "Save" was pressed: what is missing is said. */
  const [asked, setAsked] = useState(false);
  const now: Scope = scopes[scope] ?? { status: 'loading', setting: null, choice: { way: '', parts: [] } };
  const code = item?.code ?? null;
  /** A change had no answer, so what the server has is read again before the next one. */
  const [doubt, setDoubt] = useState(false);

  const change = (key: string, next: Partial<Scope>) => setScopes((before) => ({ ...before, [key]: { ...(before[key] ?? { status: 'loading', setting: null, choice: { way: '', parts: [] } }), ...next } }));
  const waiting = now.status === 'loading' && code !== null;
  useEffect(() => {
    if (!waiting || code === null) return;
    let current = true;
    void readSetting(client, code, scope).then((read) => {
      if (!current) return;
      if (read.ok) change(scope, { status: 'ready', setting: read.data, choice: choiceOf(read.data) });
      else change(scope, { status: 'failed', failure: read.failure });
    });
    return () => {
      current = false;
    };
  }, [client, code, scope, waiting]);

  const byCode = useMemo(() => new Map(items.map((one) => [one.code, { name_ar: one.name_ar, name_en: one.name_en ?? one.name_ar }])), [items]);
  const known: Vocabulary | null = words.status === 'ready' ? { words: words.data, own: code, items: byCode } : null;

  const keyOf = (key: string, parts: readonly FormulaPart[]) => JSON.stringify([key, parts]);
  const key = keyOf(scope, now.choice.parts);
  const local = known && now.choice.way === 'FORMULA' ? problemsOf(now.choice.parts, known) : [];
  const toCheck = code !== null && known !== null && now.choice.way === 'FORMULA' && local.length === 0 && answer?.key !== key;
  // The server has the last word, and it alone sees a circle; asked once the typing rests.
  useEffect(() => {
    if (!toCheck || code === null) return;
    let current = true;
    const timer = setTimeout(() => {
      const [, parts] = JSON.parse(key) as [string, FormulaPart[]];
      void callApi(() => payrollApi.checkFormula(client, 'ALLOWANCE', code, { pay_group_id: scope || null, parts })).then((outcome) => {
        if (!current) return;
        setAnswer(outcome.ok ? { key, problems: outcome.data.problems.map((problem) => ({ code: problem.code, at: problem.at, names: problem.items.flatMap((one) => byCode.get(one)?.name_ar ?? []) })) } : { key, problems: [], failed: true });
      });
    }, CHECK_AFTER_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [toCheck, client, code, key, scope, byCode]);

  const said = answer?.key === key ? answer : null;

  /** False when something is missing or wrong here; the first place of it is then on the screen. */
  function check(): boolean {
    setAsked(true);
    for (const [one, { status, setting, choice }] of Object.entries(scopes)) {
      // A stored formula nobody touched does not stand in the way, also when an item of it was turned off since.
      if (status !== 'ready' || (choice.way !== '' && choice.way !== 'FORMULA') || (setting && !differs(choice, choiceOf(setting)))) continue;
      const bad = choice.way === '' || !known || problemsOf(choice.parts, known).length > 0 || (answer?.key === keyOf(one, choice.parts) && answer.problems.length > 0);
      if (bad) {
        setScope(one);
        return false;
      }
    }
    return true;
  }

  /** Saves what was changed, the company first. `saved` = the item as it is now, which may be a new one. */
  async function save(saved: PayItem, named: (code: string) => string | undefined): Promise<ValueOutcome> {
    let after = saved;
    let changed = false;
    for (const [one, { status, setting: kept, choice }] of Object.entries(scopes)) {
      if (status !== 'ready' || (!kept && !doubt && choice.way !== 'FORMULA')) continue;
      let setting = doubt ? null : kept;
      if (!setting) {
        const read = await readSetting(client, saved.code, one);
        if (!read.ok) return { kind: 'notSaved' };
        setting = read.data;
        change(one, { setting });
      }
      if (!differs(choice, choiceOf(setting))) continue;
      const input = inputOf(setting, choice);
      const outcome = await callApi(() => payrollApi.setPayItemSetting(client, 'ALLOWANCE', saved.code, one || null, input));
      let result: PayItemSetting | null = outcome.ok ? outcome.data : null;
      if (!outcome.ok) {
        const { failure } = outcome;
        const problems = refusedFormula(failure, named);
        setScope(one);
        if (problems.length > 0) {
          setAnswer({ key: keyOf(one, choice.parts), problems });
          return { kind: 'atField' };
        }
        const stale = failure.details.some((detail) => detail.code === 'STALE_VERSION');
        const unsure = ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(failure.code);
        if (!stale && !unsure) return { kind: 'refused', failure };
        const read = await readSetting(client, saved.code, one);
        setDoubt(!read.ok);
        if (!read.ok) return { kind: stale ? 'stale' : 'unknown' };
        if (differs(choice, choiceOf(read.data))) {
          // What was chosen here stays; the next try starts from the state of now.
          change(one, { setting: read.data });
          return { kind: read.data.version === setting.version ? 'notSaved' : 'stale' };
        }
        result = read.data;
      }
      if (!result) continue;
      changed = true;
      change(one, { setting: result, choice: choiceOf(result) });
      if (one === WHOLE_COMPANY) after = { ...after, calculation: result.calculation };
    }
    setDoubt(false);
    return { kind: 'saved', item: after, changed };
  }

  return {
    scope,
    setScope,
    now,
    known,
    wordsFailure: words.status === 'failed' ? words.failure : null,
    reloadWords,
    retry: () => change(scope, { status: 'loading' }),
    choose: (next: Partial<Choice>) => change(scope, { choice: { ...now.choice, ...next } }),
    problems: local.length > 0 ? local : (said?.problems ?? []),
    /** The server could not be asked about the formula on the screen. */
    unchecked: said?.failed === true,
    asked,
    isBad: asked && !(now.setting && !differs(now.choice, choiceOf(now.setting))) && (now.choice.way === '' || local.length > 0 || (said?.problems.length ?? 0) > 0),
    changedScopes: Object.entries(scopes).flatMap(([one, { setting, choice }]) => (setting && differs(choice, choiceOf(setting)) ? [one] : [])),
    check,
    save,
  };
}
export type ItemValue = ReturnType<typeof useItemValue>;

const readSetting = (client: ApiClient, code: string, scope: string) => callApi(() => payrollApi.payItemSetting(client, 'ALLOWANCE', code, scope || null));
