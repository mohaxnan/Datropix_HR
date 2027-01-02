import { type FormEvent, useEffect, useRef, useState } from 'react';
import { currentLocale } from '@/app/i18n';
import { Link } from '@/app/router';
import { ApiFailureState, DeniedState, LoadingSpinner } from '@/components/states';
import { SaveFailureMessage } from '@/components/states/ApiFailureState';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { OVERTIME_WHOLE_KEY } from '@/modules/settings/settingsModel';
import { sectionDef } from '@/modules/settings/settingsSections';
import { TIME_PATHS } from '@/modules/time/paths';
import { FormulaField, FormulaSentence } from '../../formula/FormulaField';
import { type FormulaPart, type FormulaProblem, type Vocabulary, frameAround, problemsOf, sameParts, withNamesApart } from '../../formula/formulaModel';
import { payrollApi } from '../../payrollApi';
import type { AttendanceItem, FormulaCheck } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { useSettingsGroup } from '../settingsGroup';
import { BackLink, FORM_ID, FormHead, isFormAddress } from './ItemFormPage';
import type { SettableGroups } from './ItemValueFields';
import type { Said } from './ItemsCard';
import { ExampleLine } from './ExampleLine';
import { LeaveQuestion } from './LeaveQuestion';
import { WayChoice } from './WayChoice';
import { type AdditionWays, choosesWay, sameWays, statedWays, waysInForce } from './additionWays';
import { switchEffects } from './attendanceEffects';
import { type Stated, type Words, changeAttendanceItem, statedOf, useAttendanceItems, useGroupSource } from './attendanceItemChanges';
import { type AttendanceCode, attendanceKind, groupItemsHref, hasLongRule } from './itemPaths';
import { useTrouble } from './itemTrouble';
import { MAX_DESCRIPTION } from './useItemForm';
import { lineNames } from './lineNames';
import { type Switched, ruleKeyOf } from './attendanceRules';

// The form of what attendance, leave or a violation works out (T-0280 S3d, S3h): what a day or an hour of it is priced from, for the
// company or one pay group, and the company's words about it. The fixed part around it belongs to the server and is only shown; of
// overtime it can be written too, while the company's setting `payroll.overtime_whole_formula` is on (T-0280 S3n).

const CHECK_AFTER_MS = 600;
/** What a base starts from where a whole formula stands: the one that is built in for overtime. */
const START_BASE: readonly FormulaPart[] = [{ type: 'VARIABLE', key: 'FULL_PACKAGE' }];
/** FORMULA: the base alone is written. WHOLE: overtime, all of its formula (T-0280 S3n). */
type Way = 'AS_COMPANY' | 'FORMULA' | 'WHOLE';
type Take = 'AS_COMPANY' | 'ON' | 'OFF';
const NOTHING_TRIED = { base: false, take: false, text: false, paid: false };

interface Props {
  code: AttendanceCode;
  /** The id of the pay group it is set for; empty: the company. */
  group: string;
  groups: SettableGroups;
  onSaid: (said: Said) => void;
}

/** The sentence of the server in the language of the page. */
export function useServerSentence() {
  const { i18n } = usePayrollTranslation();
  const language = currentLocale(i18n) === 'en' ? 'en' : 'ar';
  return ({ formula }: Pick<AttendanceItem, 'formula'>) => withNamesApart(formula.sentence[language], language);
}

export function AttendanceItemPage(props: Props) {
  const { t } = usePayrollTranslation();
  const { code, group, groups } = props;
  const kind = attendanceKind(code);
  const mayChange = usePermissions().can(PERMISSION.payrollComponentManage);
  const list = useAttendanceItems(group);
  // A group that has a base of its own can go back to that of the company: it is shown before.
  const company = useAttendanceItems('');
  const title = t('paySettings.items.form.editNamed', { name: t(`line.${code}`) });
  const item = list.state.status === 'ready' ? list.state.data.items.find((one) => one.code === code) : undefined;
  // Nothing is typed for a group that may turn out not to be there, or before it is known what the company does.
  const waits = group !== '' && (groups.loading || company.state.status === 'loading');
  if (mayChange && list.state.status === 'ready' && item && !waits) {
    const ofCompany = company.state.status === 'ready' ? company.state.data.items.find((one) => one.code === code) : undefined;
    return <AttendanceForm {...props} title={title} opened={item} company={group ? ofCompany : undefined} openedWords={{ base: list.state.data.base_words, whole: list.state.data.formula_words ?? null }} />;
  }
  return (
    <>
      <FormHead kind={kind} title={title} />
      <BackLink kind={kind} />
      {!mayChange ? (
        <DeniedState />
      ) : list.state.status === 'loading' || waits ? (
        <LoadingSpinner />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : (
        <p role="status">{t(`paySettings.items.form.notHere.${kind}`)}</p>
      )}
    </>
  );
}

const takeOf = ({ enabled }: Stated): Take => (enabled === null ? 'AS_COMPANY' : enabled ? 'ON' : 'OFF');

function AttendanceForm({ code, group, groups, onSaid, title, opened, company, openedWords }: Props & { title: string; opened: AttendanceItem; company?: AttendanceItem; openedWords: Words }) {
  const { t } = usePayrollTranslation();
  const kind = attendanceKind(code);
  const client = useApiClient();
  const { can } = usePermissions();
  const sentenceOf = useServerSentence();
  const language = currentLocale(usePayrollTranslation().i18n) === 'en' ? 'en' : 'ar';
  const [item, setItem] = useState(opened);
  const [{ base: words, whole: wholeWords }, setWords] = useState(openedWords);
  const wayOf = (one: AttendanceItem): Way => (group && one.base_inherited ? 'AS_COMPANY' : one.whole_formula ? 'WHOLE' : 'FORMULA');
  const baseOf = (one: AttendanceItem) => (one.whole_formula ? START_BASE : one.base);
  const [way, setWay] = useState<Way>(() => wayOf(opened));
  const [parts, setParts] = useState<readonly FormulaPart[]>(() => baseOf(opened));
  const [whole, setWhole] = useState<readonly FormulaPart[]>(opened.formula.parts);
  const [take, setTake] = useState<Take>(() => takeOf(statedOf(opened)));
  const [description, setDescription] = useState(opened.description ?? '');
  const [paid, setPaid] = useState<AdditionWays | null>(() => statedWays(opened));
  /** The server refused the text. */
  const [refusedText, setRefusedText] = useState(false);
  const [saving, setSaving] = useState(false);
  const [asked, setAsked] = useState(false);
  const [doubt, setDoubt] = useState(false);
  /** What the server said about exactly these parts. */
  const [answer, setAnswer] = useState<{ key: string; problems: FormulaProblem[]; sentence?: FormulaCheck['sentence']; failed?: boolean } | null>(null);
  /** What tries without an answer have sent: it may be saved, so the screen alone says what is wanted. */
  const tried = useRef(NOTHING_TRIED);
  /** Letters were dropped from the formula, perhaps by the very press on "save": what would be saved is not what he typed. */
  const dropped = useRef(false);
  const source = useGroupSource(group);
  const trouble = useTrouble({});
  const formRef = useRef<HTMLFormElement>(null);
  const ended = useRef(false);
  const mounted = useRef(true);

  /** For a group the switch is here; that of the company stands in the list. */
  const switches = group !== '' && item.may_switch;
  const mayWrite = item.may_write_formula === true && wholeWords !== null;
  /** A whole formula is written, or stands here although none can be written now. */
  const offersWhole = mayWrite || (item.whole_formula === true && (!item.base_inherited || group === ''));
  const writes = way === 'FORMULA' || (way === 'WHOLE' && mayWrite);
  const known: Vocabulary = { words: way === 'WHOLE' && wholeWords ? wholeWords : words, own: null, items: new Map() };
  const [frame] = useState(() => frameAround(opened.formula.parts, opened.base));
  const baseChanged = way !== wayOf(item) || (way === 'FORMULA' && !sameParts(parts, baseOf(item))) || (way === 'WHOLE' && !sameParts(whole, item.formula.parts));
  const takeChanged = switches && take !== takeOf(statedOf(item));
  const text = description.trim();
  const textChanged = group === '' && text !== (item.description ?? '');
  const tooLong = textChanged && [...text].length > MAX_DESCRIPTION;
  const paidChanged = choosesWay(item) && !sameWays(paid, statedWays(item));
  const unsaved = baseChanged || takeChanged || textChanged || paidChanged;
  const home = useSettingsGroup().stay(groupItemsHref(kind, group));
  const guard = useLeaveGuard(unsaved || saving, home);

  const written = way === 'WHOLE' ? whole : parts;
  const key = JSON.stringify(way === 'WHOLE' ? { formula: whole } : { base: parts });
  const local = writes ? problemsOf(written, known) : [];
  const said = answer?.key === key ? answer : null;
  const problems = writes ? (local.length > 0 ? local : (said?.problems ?? [])) : [];
  const toCheck = writes && baseChanged && local.length === 0 && !said;
  // The server has the last word; asked once the typing rests.
  useEffect(() => {
    if (!toCheck) return;
    let current = true;
    const timer = setTimeout(() => {
      void callApi(() => payrollApi.checkAttendanceBase(client, code, JSON.parse(key) as { base: FormulaPart[] } | { formula: FormulaPart[] })).then((outcome) => {
        if (current) setAnswer(outcome.ok ? { key, problems: outcome.data.problems.map((one) => ({ code: one.code, at: one.at })), sentence: outcome.data.sentence } : { key, problems: [], failed: true });
      });
    }, CHECK_AFTER_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [toCheck, client, code, key]);

  useEffect(() => {
    mounted.current = true;
    formRef.current?.focus({ preventScroll: true });
    document.documentElement.scrollTop = 0;
    return () => {
      mounted.current = false;
    };
  }, []);

  function end(text: Said | null) {
    ended.current = true;
    if (text) onSaid(text);
    // He may have got away all the same: then he is not fetched back.
    if (mounted.current && isFormAddress(kind)) guard.goTo(home);
  }

  /** It is saved otherwise now: that is shown where nothing was changed here, and the rest stays. After a try without an answer it may be this very form. */
  function rebase(now: AttendanceItem, words?: Words) {
    if (words) setWords(words);
    // A whole formula that can be written no longer cannot stay in the field.
    const closed = way === 'WHOLE' && baseChanged && now.may_write_formula !== true;
    if (closed || (!baseChanged && !tried.current.base)) {
      setWay(wayOf(now));
      setParts(baseOf(now));
      setWhole(now.formula.parts);
    }
    if (!takeChanged && !tried.current.take) setTake(takeOf(statedOf(now)));
    if (!textChanged && !tried.current.text) setDescription(now.description ?? '');
    if (!paidChanged && !tried.current.paid) setPaid(statedWays(now));
    setItem(now);
    const state = now.may_switch ? ` (${t(now.enabled ? 'paySettings.items.amount.takes.ON' : 'paySettings.items.amount.takes.OFF')})` : '';
    const paidNow = sameWays(waysInForce(now), waysInForce(item)) ? '' : `${t('common.comma')}${t('paySettings.items.pay.nowPaid', { way: waysInForce(now).ways.map((one) => t(`paySettings.items.pay.way.${one}`)).join(t('paySettings.items.form.and')) })}`;
    trouble.setNotice(closed ? t('paySettings.items.amount.whole.closed', { now: sentenceOf(now) }) : t(doubt ? 'paySettings.items.amount.staleOwn' : `paySettings.items.amount.stale.${kind}`, { now: `${sentenceOf(now)}${state}${paidNow}` }));
  }

  async function save(): Promise<'atField' | 'message' | 'closed'> {
    const before = statedOf(item);
    const wanted: Stated = {
      base: !baseChanged ? before.base : way === 'FORMULA' ? parts : null,
      formula: !baseChanged ? before.formula : way === 'WHOLE' ? whole : null,
      enabled: !switches ? before.enabled : take === 'AS_COMPANY' ? null : take === 'ON',
      ...(textChanged || tried.current.text ? { description: text } : {}),
      ...(paidChanged || tried.current.paid ? { paid } : {}),
    };
    const outcome = await changeAttendanceItem(client, item, wanted, doubt);
    setSaving(false);
    setDoubt(outcome.kind === 'unknown');
    if (outcome.kind === 'unknown') tried.current = { base: tried.current.base || baseChanged, take: tried.current.take || takeChanged, text: tried.current.text || textChanged, paid: tried.current.paid || paidChanged };
    if (outcome.kind === 'saved') {
      end({ tone: 'success', text: t(!baseChanged && !takeChanged && !paidChanged && !tried.current.base && !tried.current.take && !tried.current.paid ? 'paySettings.items.done.saved' : code === 'DISCIPLINARY_DEDUCTION' ? 'paySettings.items.done.penaltiesAfter' : 'paySettings.items.done.recalculateHousing', { name: t(`line.${code}`) }) });
      return 'closed';
    }
    if (outcome.kind === 'problems') {
      setAnswer({ key, problems: outcome.problems });
      return 'atField';
    }
    if (outcome.kind === 'gone') {
      end({ tone: 'warning', text: t('paySettings.items.amount.gone') });
      groups.reload();
      return 'closed';
    }
    if (outcome.kind === 'stale' || outcome.kind === 'closed') {
      rebase(outcome.item, outcome.words);
      tried.current = NOTHING_TRIED;
    } else if (outcome.kind === 'refused' && outcome.failure.details.some(({ field }) => field === 'description')) {
      setRefusedText(true);
      return 'atField';
    } else if (outcome.kind === 'refused') trouble.setFailure(outcome.failure);
    else trouble.lost(outcome.kind);
    return 'message';
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (saving || ended.current) return;
    trouble.clear();
    setAsked(true);
    if (writes && dropped.current) {
      // Said under the field; the next press saves what stands there.
      dropped.current = false;
      formRef.current?.querySelector<HTMLElement>('[data-formula] input')?.focus();
      return;
    }
    let result: Awaited<ReturnType<typeof save>> = 'atField';
    // A stored base nobody touched does not stand in the way.
    if (!tooLong && (!baseChanged || problems.length === 0)) {
      if (!unsaved && !doubt) return end(null);
      setSaving(true);
      result = await save();
    }
    // The errors render first.
    requestAnimationFrame(() => {
      const box = formRef.current;
      if (result === 'atField') box?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
      else if (result === 'message') box?.querySelector('[role="alert"]')?.scrollIntoView?.({ block: 'center' });
    });
  }

  /** Whether it is taken once this is saved; undefined: that of the company could not be read. */
  const on = take === 'AS_COMPANY' ? company?.enabled : take === 'ON';
  const groupName = groups.nameOf(group) ?? t('paySettings.items.amount.unknownGroup');
  const rule = ruleKeyOf(code);
  const attendance = sectionDef('ATTENDANCE');
  const payroll = sectionDef('PAYROLL');
  const names = lineNames(code);
  const family = code === 'OVERTIME' ? 'OVERTIME' : code === 'DISCIPLINARY_DEDUCTION' ? 'PENALTY' : 'TAKEN';
  // The built-in full wage follows the company's day for overtime; the legal least is worked out for every other base (`calc.rs`, overtime_line).
  /** What the group would follow; undefined: the company's could not be read. */
  const followed = company ?? (item.base_inherited ? item : undefined);
  const inForce = way === 'FORMULA' ? parts : way === 'WHOLE' ? [] : followed?.base;
  const byWhole = way === 'WHOLE' || (way === 'AS_COMPANY' && followed?.whole_formula === true);
  /** A whole formula is in force, and the company switched the writing of such formulas off. */
  const kept = byWhole && !mayWrite;
  /** The way the group would follow; null: that of the company could not be read. */
  const followedWays = company ? waysInForce(company) : item.payment_way_inherited ? waysInForce(item) : null;
  const ofFullWage = inForce !== undefined && sameParts(inForce, [{ type: 'VARIABLE', key: 'FULL_PACKAGE' }]);
  /** What the example is worked out with; a whole formula that cannot be written now cannot be asked about either. */
  const example = way === 'WHOLE' ? (mayWrite ? { formula: [...whole] } : null) : byWhole || !inForce ? null : { base: [...inForce] };
  const rules = code === 'OVERTIME' && can(PERMISSION.timeAttendanceRead) ? { href: TIME_PATHS.policies, text: t('paySettings.items.openPolicy') } : code === 'DISCIPLINARY_DEDUCTION' && can(PERMISSION.disciplineRuleManage) ? { href: '/discipline/table', text: t('paySettings.items.basis.DISCIPLINARY_DEDUCTION') } : rule && attendance?.readCodes.some(can) ? { href: `${attendance.href}?focus=${rule}`, text: t('paySettings.items.amount.rulesLink') } : null;
  return (
    <>
      <FormHead
        kind={kind}
        title={title}
        actions={
          <>
            <Button type="submit" form={FORM_ID} disabled={saving} className="max-md:h-11">
              {t(saving ? 'paySettings.items.form.saving' : 'paySettings.items.form.saveChanges')}
            </Button>
            <Button type="button" variant="outline" disabled={saving} className="max-md:h-11" onClick={() => guard.goTo(home)}>
              {t('paySettings.items.form.cancel')}
            </Button>
          </>
        }
      />
      <LeaveQuestion guard={guard} text={t(`paySettings.items.form.leave.${kind}`)} onLeave={() => undefined} wait={saving ? t(`paySettings.items.form.stillSaving.${kind}`) : undefined} />
      <BackLink kind={kind} />
      <form ref={formRef} id={FORM_ID} noValidate tabIndex={-1} aria-label={title} onSubmit={(event) => void submit(event)} className="mx-auto flex max-w-175 flex-col gap-6 outline-none max-md:pb-20">
        {asked && (tooLong || refusedText || (problems.length > 0 && (baseChanged || said?.problems.length))) ? (
          <InlineMessage tone="danger" role="alert">
            {t('paySettings.items.form.summary')}
          </InlineMessage>
        ) : trouble.failure ? (
          <SaveFailureMessage failure={trouble.failure} />
        ) : null}
        {trouble.message}
        <SettingsCard id="item-details" title={t(`paySettings.items.form.details.${kind}`)}>
          <div className="grid items-start gap-4 sm:grid-cols-2">
            <Field label={t('paySettings.items.form.nameEn')}>{(control) => <Input {...control} lang="en" dir="ltr" disabled value={names.name_en} />}</Field>
            <Field label={t('paySettings.items.form.nameAr')}>{(control) => <Input {...control} lang="ar" dir="rtl" disabled value={names.name_ar} />}</Field>
          </div>
          <p className="text-sm text-muted-foreground">{t('paySettings.items.amount.fixedName')}</p>
          <Field
            label={t('paySettings.items.form.field.description')}
            hint={group ? t('paySettings.items.amount.fixedDescription') : t('paySettings.items.form.descriptionReady', { text: t(`paySettings.items.what.${code}`) })}
            error={asked && tooLong ? t('paySettings.items.form.descriptionLong') : refusedText ? t('paySettings.items.form.descriptionRefused') : undefined}
          >
            {(control) => (
              <textarea
                {...control}
                rows={3}
                dir="auto"
                disabled={group !== '' || saving}
                className={cn(controlClasses, 'h-auto py-2')}
                value={group ? (item.description ?? t(`paySettings.items.what.${code}`)) : description}
                onChange={({ target }) => {
                  setDescription(target.value);
                  setRefusedText(false);
                }}
              />
            )}
          </Field>
        </SettingsCard>
        <SettingsCard id="item-amount" title={t(`paySettings.items.amount.title.${kind}`)} about={t(`paySettings.items.amount.about.${offersWhole ? 'OVERTIME_WHOLE' : family}`)}>
          <p className="text-sm font-medium">{group ? t('paySettings.items.amount.forGroup', { name: groupName }) : t('paySettings.items.amount.forCompany')}</p>
          {switches ? (
            <Field label={t('paySettings.items.amount.take')}>
              {(control) => (
                <Select {...control} disabled={saving} className="max-md:h-11" value={take} onChange={({ target }) => setTake(target.value as Take)}>
                  {(['AS_COMPANY', 'ON', 'OFF'] as const).map((one) => (
                    <option key={one} value={one}>
                      {t(`paySettings.items.amount.takes.${one}`)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          ) : null}
          {takeChanged ? (
            <div role="status" data-effects className="flex flex-col gap-2">
              {on === false ? null : <InlineMessage tone="warning">{t('paySettings.items.turn.check')}</InlineMessage>}
              <ul className="flex list-disc flex-col gap-1.5 ps-5 text-sm">
                {switchEffects(t, { code: code as Switched | 'ABSENCE', was: item.enabled, on, group: groupName, asCompany: take === 'AS_COMPANY', hasEffect: item.has_effect, source }).map((effect) => (
                  <li key={effect}>{effect}</li>
                ))}
              </ul>
            </div>
          ) : null}
          <Field label={t('paySettings.items.value.way')} required>
            {(control) => (
              <Select {...control} disabled={saving} className="max-md:h-11" value={way} onChange={({ target }) => {
                  dropped.current = false;
                  setWay(target.value as Way);
                }}>
                {[...(group ? (['AS_COMPANY'] as const) : []), 'FORMULA' as const, ...(offersWhole ? (['WHOLE'] as const) : [])].map((one) => (
                  <option key={one} value={one}>
                    {t(`paySettings.items.value.ways.${one === 'FORMULA' && offersWhole ? 'BASE' : one}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          {writes ? (
            <FormulaField
              key={way}
              label={t('formula.label')}
              known={known}
              value={written}
              problems={problems}
              checking={said?.failed ? t('formula.unchecked') : null}
              shown={asked}
              disabled={saving}
              whole={way === 'WHOLE'}
              frame={way === 'WHOLE' ? null : frame}
              // In place of a whole formula the fixed part is not known here: the server says the sentence.
              sentence={way === 'FORMULA' && !frame ? (said?.sentence ? withNamesApart(said.sentence[language], language) : null) : undefined}
              onDropped={(now) => (dropped.current = now)}
              onChange={way === 'WHOLE' ? setWhole : setParts}
            />
          ) : way === 'WHOLE' ? (
            <FormulaSentence title={t('paySettings.items.amount.whole.inForce')} text={sentenceOf(item)} />
          ) : followed ? (
            <FormulaSentence title={t('paySettings.items.value.companyFormula')} text={sentenceOf(followed)} />
          ) : null}
          {example ? <ExampleLine code={code} written={example} ready={problems.length === 0} words={known.words} /> : null}
          {kept ? (
            <InlineMessage>
              <p>{t(way === 'WHOLE' ? 'paySettings.items.amount.whole.kept' : 'paySettings.items.amount.whole.keptCompany')}</p>
              {payroll?.readCodes.some(can) ? (
                <Link href={`${payroll.href}?focus=${OVERTIME_WHOLE_KEY}`} className="inline-flex items-center underline underline-offset-4 hover:no-underline max-md:min-h-11">
                  {t('paySettings.items.amount.whole.setting')}
                </Link>
              ) : null}
            </InlineMessage>
          ) : null}
          {baseChanged && !takeChanged && family !== 'PENALTY' ? <p role="status" className="text-sm">{t('paySettings.items.turn.reach.runs')}</p> : null}
          {family === 'OVERTIME' && way === 'AS_COMPANY' && !followed ? null : <InlineMessage>{t(`paySettings.items.amount.limit.${family !== 'OVERTIME' ? family : byWhole ? 'OVERTIME_WHOLE' : ofFullWage ? 'OVERTIME_FULL' : 'OVERTIME'}`)}</InlineMessage>}
        </SettingsCard>
        {choosesWay(item) ? (
          <SettingsCard id="item-payment" title={t('paySettings.items.pay.title')} about={t('paySettings.items.pay.questionOvertime')}>
            <p className="text-sm font-medium">{group ? t('paySettings.items.amount.forGroup', { name: groupName }) : t('paySettings.items.amount.forCompany')}</p>
            <WayChoice
              value={paid}
              company={followedWays}
              start={followedWays ?? waysInForce(item)}
              offered={{ offered_payment_ways: item.offered_payment_ways ?? [], payment_way: item.payment_way ?? 'IN_RUN' }}
              forGroup={group !== ''}
              overtime
              disabled={saving}
              onChange={setPaid}
            />
            {paidChanged && !baseChanged ? <p role="status" className="text-sm">{t('paySettings.items.turn.reach.runs')}</p> : null}
          </SettingsCard>
        ) : null}
        {rules || hasLongRule(code) ? (
          <SettingsCard id="item-rules" title={t(`paySettings.items.amount.rules.${family}`)} about={t(`paySettings.items.amount.rulesAbout.${hasLongRule(code) ? code : family}`)}>
            {rules ? (
              <Link href={rules.href} className="inline-flex items-center self-start text-sm underline underline-offset-4 hover:no-underline max-md:min-h-11">
                {rules.text}
              </Link>
            ) : null}
          </SettingsCard>
        ) : null}
      </form>
    </>
  );
}
