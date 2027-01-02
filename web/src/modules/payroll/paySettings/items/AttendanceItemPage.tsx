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
import { sectionDef } from '@/modules/settings/settingsSections';
import { TIME_PATHS } from '@/modules/time/paths';
import { FormulaField, FormulaSentence } from '../../formula/FormulaField';
import { type FormulaPart, type FormulaProblem, type Vocabulary, frameAround, problemsOf, sameParts, withNamesApart } from '../../formula/formulaModel';
import { payrollApi } from '../../payrollApi';
import type { AttendanceItem } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { BackLink, FORM_ID, FormHead, isFormAddress } from './ItemFormPage';
import type { SettableGroups } from './ItemValueFields';
import type { Said } from './ItemsCard';
import { LeaveQuestion } from './LeaveQuestion';
import { switchEffects } from './attendanceEffects';
import { type Stated, changeAttendanceItem, statedOf, useAttendanceItems, useGroupSource } from './attendanceItemChanges';
import { type AttendanceCode, attendanceKind, groupItemsHref } from './itemPaths';
import { useTrouble } from './itemTrouble';
import { MAX_DESCRIPTION } from './useItemForm';
import { lineNames } from './lineNames';
import { type Switched, ruleKeyOf } from './attendanceRules';

// The form of what attendance, leave or a violation works out (T-0280 S3d, S3h): what a day or an hour of it is priced from, for the
// company or one pay group, and the company's words about it. The fixed part around it belongs to the server and is only shown.

const CHECK_AFTER_MS = 600;
type Way = 'AS_COMPANY' | 'FORMULA';
type Take = 'AS_COMPANY' | 'ON' | 'OFF';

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
    return <AttendanceForm {...props} title={title} opened={item} company={group ? ofCompany : undefined} words={list.state.data.base_words} />;
  }
  return (
    <>
      <FormHead kind={kind} title={title} />
      <BackLink kind={kind} href={groupItemsHref(kind, group)} />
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

function AttendanceForm({ code, group, groups, onSaid, title, opened, company, words }: Props & { title: string; opened: AttendanceItem; company?: AttendanceItem; words: Vocabulary['words'] }) {
  const { t } = usePayrollTranslation();
  const kind = attendanceKind(code);
  const client = useApiClient();
  const { can } = usePermissions();
  const sentenceOf = useServerSentence();
  const [item, setItem] = useState(opened);
  const wayOf = (one: AttendanceItem): Way => (group && one.base_inherited ? 'AS_COMPANY' : 'FORMULA');
  const [way, setWay] = useState<Way>(() => wayOf(opened));
  const [parts, setParts] = useState<readonly FormulaPart[]>(opened.base);
  const [take, setTake] = useState<Take>(() => takeOf(statedOf(opened)));
  const [description, setDescription] = useState(opened.description ?? '');
  /** The server refused the text. */
  const [refusedText, setRefusedText] = useState(false);
  const [saving, setSaving] = useState(false);
  const [asked, setAsked] = useState(false);
  const [doubt, setDoubt] = useState(false);
  /** What the server said about exactly these parts. */
  const [answer, setAnswer] = useState<{ key: string; problems: FormulaProblem[]; failed?: boolean } | null>(null);
  /** What tries without an answer have sent: it may be saved, so the screen alone says what is wanted. */
  const tried = useRef({ base: false, take: false, text: false });
  const source = useGroupSource(group);
  const trouble = useTrouble({});
  const formRef = useRef<HTMLFormElement>(null);
  const ended = useRef(false);
  const mounted = useRef(true);

  /** For a group the switch is here; that of the company stands in the list. */
  const switches = group !== '' && item.may_switch;
  const known: Vocabulary = { words, own: null, items: new Map() };
  const [frame] = useState(() => frameAround(opened.formula.parts, opened.base));
  const baseChanged = way !== wayOf(item) || (way === 'FORMULA' && !sameParts(parts, item.base));
  const takeChanged = switches && take !== takeOf(statedOf(item));
  const text = description.trim();
  const textChanged = group === '' && text !== (item.description ?? '');
  const tooLong = textChanged && [...text].length > MAX_DESCRIPTION;
  const unsaved = baseChanged || takeChanged || textChanged;
  const home = groupItemsHref(kind, group);
  const guard = useLeaveGuard(unsaved || saving, home);

  const key = JSON.stringify(parts);
  const local = way === 'FORMULA' ? problemsOf(parts, known) : [];
  const said = answer?.key === key ? answer : null;
  const problems = way === 'FORMULA' ? (local.length > 0 ? local : (said?.problems ?? [])) : [];
  const toCheck = way === 'FORMULA' && baseChanged && local.length === 0 && !said;
  // The server has the last word; asked once the typing rests.
  useEffect(() => {
    if (!toCheck) return;
    let current = true;
    const timer = setTimeout(() => {
      void callApi(() => payrollApi.checkAttendanceBase(client, code, JSON.parse(key) as FormulaPart[])).then((outcome) => {
        if (current) setAnswer(outcome.ok ? { key, problems: outcome.data.problems.map((one) => ({ code: one.code, at: one.at })) } : { key, problems: [], failed: true });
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
  function rebase(now: AttendanceItem) {
    if (!baseChanged && !tried.current.base) {
      setWay(wayOf(now));
      setParts(now.base);
    }
    if (!takeChanged && !tried.current.take) setTake(takeOf(statedOf(now)));
    if (!textChanged && !tried.current.text) setDescription(now.description ?? '');
    setItem(now);
    const state = now.may_switch ? ` (${t(now.enabled ? 'paySettings.items.amount.takes.ON' : 'paySettings.items.amount.takes.OFF')})` : '';
    trouble.setNotice(t(doubt ? 'paySettings.items.amount.staleOwn' : `paySettings.items.amount.stale.${kind}`, { now: `${sentenceOf(now)}${state}` }));
  }

  async function save(): Promise<'atField' | 'message' | 'closed'> {
    const before = statedOf(item);
    const wanted: Stated = {
      base: !baseChanged ? before.base : way === 'FORMULA' ? parts : null,
      enabled: !switches ? before.enabled : take === 'AS_COMPANY' ? null : take === 'ON',
      ...(textChanged || tried.current.text ? { description: text } : {}),
    };
    const outcome = await changeAttendanceItem(client, item, wanted, doubt);
    setSaving(false);
    setDoubt(outcome.kind === 'unknown');
    if (outcome.kind === 'unknown') tried.current = { base: tried.current.base || baseChanged, take: tried.current.take || takeChanged, text: tried.current.text || textChanged };
    if (outcome.kind === 'saved') {
      end({ tone: 'success', text: t(!baseChanged && !takeChanged && !tried.current.base && !tried.current.take ? 'paySettings.items.done.saved' : code === 'DISCIPLINARY_DEDUCTION' ? 'paySettings.items.done.penaltiesAfter' : 'paySettings.items.done.recalculateHousing', { name: t(`line.${code}`) }) });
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
    if (outcome.kind === 'stale') {
      rebase(outcome.item);
      tried.current = { base: false, take: false, text: false };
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
  const names = lineNames(code);
  const family = code === 'OVERTIME' ? 'OVERTIME' : code === 'DISCIPLINARY_DEDUCTION' ? 'PENALTY' : 'TAKEN';
  // The built-in full wage follows the company's day for overtime; the legal least is worked out for every other base (`calc.rs`, overtime_line).
  const inForce = way === 'FORMULA' ? parts : (company ?? item).base;
  const ofFullWage = sameParts(inForce, [{ type: 'VARIABLE', key: 'FULL_PACKAGE' }]);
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
      <BackLink kind={kind} href={home} />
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
        <SettingsCard id="item-amount" title={t(`paySettings.items.amount.title.${kind}`)} about={t(`paySettings.items.amount.about.${family}`)}>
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
              <Select {...control} disabled={saving} className="max-md:h-11" value={way} onChange={({ target }) => setWay(target.value as Way)}>
                {(group ? (['AS_COMPANY', 'FORMULA'] as const) : (['FORMULA'] as const)).map((one) => (
                  <option key={one} value={one}>
                    {t(`paySettings.items.value.ways.${one}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          {way === 'FORMULA' ? (
            <FormulaField label={t('formula.label')} known={known} value={parts} problems={problems} checking={said?.failed ? t('formula.unchecked') : null} shown={asked} disabled={saving} frame={frame} onChange={setParts} />
          ) : company || item.base_inherited ? (
            <FormulaSentence title={t('paySettings.items.value.companyFormula')} text={sentenceOf(company ?? item)} />
          ) : null}
          {baseChanged && !takeChanged && family !== 'PENALTY' ? <p role="status" className="text-sm">{t('paySettings.items.turn.reach.runs')}</p> : null}
          <InlineMessage>{t(`paySettings.items.amount.limit.${family === 'OVERTIME' && ofFullWage ? 'OVERTIME_FULL' : family}`)}</InlineMessage>
        </SettingsCard>
        {rules ? (
          <SettingsCard id="item-rules" title={t(`paySettings.items.amount.rules.${family}`)} about={t(`paySettings.items.amount.rulesAbout.${family}`)}>
            <Link href={rules.href} className="inline-flex items-center self-start text-sm underline underline-offset-4 hover:no-underline max-md:min-h-11">
              {rules.text}
            </Link>
          </SettingsCard>
        ) : null}
      </form>
    </>
  );
}
