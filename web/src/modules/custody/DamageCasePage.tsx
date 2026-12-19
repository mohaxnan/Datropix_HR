import { SearchXIcon } from 'lucide-react';
import { type ReactNode, useEffect, useId, useState } from 'react';
import { Link, usePathname } from '@/app/router';
import { RecordPapers } from '@/components/attachments/RecordPapers';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Ltr, Notice } from '@/modules/approvals/approvalsUi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useEmployeeDirectory, useMonthLabel, useMyEmployee } from '@/modules/time/timeUi';
import { AnswerDialog, CorrectCaseDialog, DecideDialog, ObjectDialog, PaymentDialog, SecondPersonNote, TakeBackDialog, TellDialog, WaiveDialog } from './DamageDialogs';
import { custodyApi } from './custodyApi';
import type { DamageCase } from './custodyTypes';
import { Money } from './custodyUi';
import { damageStageOf, notTold } from './damageModel';
import { DamageBadge } from './damageUi';
import { CUSTODY_PATHS } from './paths';
import { useCustodyTranslation } from './useCustodyTranslation';

/** The code custody registered for the papers of a case: `custody::damage_files::OWNER_TYPE`. */
const CASE_PAPER_OWNER_TYPE = 'custody_damage_case';

/** `/custody/damage-cases/<id>` */
export function DamageCaseRoutePage() {
  const id = usePathname().replace(/\/+$/, '').split('/').pop() ?? '';
  return <DamageCasePage key={id} id={id} />;
}

/**
 * One damaged, lost or incomplete item: what happened, what was decided and why, the money, the objection and its
 * answer. The employee reads the same case in words meant for him; nobody acts on a case of his own as HR.
 * The first time he opens his own charge the server is told: his time to object starts that day.
 */
export function DamageCasePage({ id }: { id: string }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const me = useMyEmployee();
  const { state, reload, setData } = useApiLoad(() => custodyApi.getDamageCase(client, id), [client, id]);
  const myId = me.state.status === 'ready' ? me.state.data.employee_id : null;
  // Without the right the server shows nobody a case but his own.
  const own = state.status === 'ready' && (myId ? state.data.employee_id === myId : me.state.status === 'failed' && !can(PERMISSION.custodyDamageManage));
  const [opened, setOpened] = useState<'todo' | 'done' | 'failed'>('todo');
  const toOpen = own && notTold(state.data) && opened === 'todo';
  useEffect(() => {
    if (!toOpen) return;
    let active = true;
    void callApi(() => custodyApi.openCharge(client, id)).then((outcome) => {
      if (!active) return;
      setOpened(outcome.ok ? 'done' : 'failed');
      if (outcome.ok) setData(outcome.data);
    });
    return () => {
      active = false;
    };
  }, [toOpen, client, id, setData]);
  const toMine = own || !can(PERMISSION.custodyDamageManage);
  const back = (
    <p className="mb-4 text-sm">
      <Link
        href={toMine ? CUSTODY_PATHS.mine : CUSTODY_PATHS.damageCases}
        className="inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline sm:min-h-0"
      >
        {t(toMine ? 'damage.backMine' : 'damage.back')}
      </Link>
    </p>
  );
  // Whose case it is decides the words and the steps: both answers are needed first.
  if (state.status === 'loading' || me.state.status === 'loading' || toOpen) return <LoadingState lines={8} />;
  if (state.status === 'failed') {
    return (
      <>
        {back}
        {state.failure.code === 'NOT_FOUND' ? (
          <EmptyState icon={SearchXIcon} title={t('damage.notFoundTitle')} description={t('damage.notFound')} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        )}
      </>
    );
  }
  // Not "denied": then an employee would read his own case as HR does, and would not be told.
  if (me.state.status === 'failed' && me.state.failure.kind !== 'denied') {
    return (
      <>
        {back}
        <ApiFailureState failure={me.state.failure} onRetry={me.reload} />
      </>
    );
  }
  return (
    <>
      {back}
      {opened === 'failed' && own && notTold(state.data) ? (
        <InlineMessage tone="warning" role="alert" className="mb-4">
          <p>{t('damage.openFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" onClick={() => setOpened('todo')}>
            {t('clearance.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      <Case item={state.data} own={own} reload={reload} onChanged={setData} />
    </>
  );
}

type Step = 'correct' | 'decide' | 'tell' | 'answer' | 'waive' | 'pay' | 'object' | 'takeBack';
const DIALOGS = { correct: CorrectCaseDialog, decide: DecideDialog, tell: TellDialog, answer: AnswerDialog, waive: WaiveDialog, pay: PaymentDialog, object: ObjectDialog, takeBack: TakeBackDialog };

/** What can be done now, the main step first. */
function stepsOf(item: DamageCase, own: boolean): Step[] {
  const stage = damageStageOf(item);
  if (own) return stage === 'CAN_OBJECT' || stage === 'NOT_TOLD' ? ['object'] : stage === 'OBJECTED' ? ['takeBack'] : [];
  if (stage === 'UNDECIDED') return ['decide', 'correct'];
  if (stage === 'NOT_TOLD') return ['tell', 'pay', 'waive'];
  // Who decided the charge does not answer; the server says who may.
  if (stage === 'OBJECTED') return item.may_answer ? ['answer', 'waive'] : ['waive'];
  return stage === 'CAN_OBJECT' || stage === 'DUE' ? ['pay', 'waive'] : [];
}

function Case({ item, own, reload, onChanged }: { item: DamageCase; own: boolean; reload: () => void; /** The case as the server answered. */ onChanged: (item: DamageCase) => void }) {
  const { t } = useCustodyTranslation();
  const { can } = usePermissions();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory();
  const [step, setStep] = useState<Step | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const steps = own || can(PERMISSION.custodyDamageManage) ? stepsOf(item, own) : [];
  const StepDialog = step ? DIALOGS[step] : null;
  return (
    <>
      <PageHeader title={t(`damage.title.${item.cause}`, { name: item.asset_name })} actions={<DamageBadge item={item} own={own} />} />
      <Notice text={notice} />
      <div className="flex max-w-3xl flex-col gap-4">
        <Situation item={item} own={own} />
        {steps.length > 0 ? (
          <div className="flex flex-col gap-2 sm:flex-row sm:flex-wrap">
            {steps.map((key, index) => (
              <Button key={key} type="button" variant={index === 0 ? 'default' : 'outline'} className="max-sm:h-11" onClick={() => setStep(key)}>
                {t(`damage.step.${key}`)}
              </Button>
            ))}
          </div>
        ) : null}
        {item.due_amount !== null ? <MoneyPart item={item} own={own} /> : null}
        {item.decided_at && item.decision_reason ? (
          <Part title={t('damage.decision')}>
            <Facts
              lines={[
                ...(item.charge_amount !== null && item.recovery ? [{ label: t('damage.how'), value: t(`damage.recovery.${item.recovery}`) }] : []),
                { label: t('damage.decidedAt'), value: dates.instant(item.decided_at) },
                ...(item.told_on || notTold(item) ? [{ label: t(own ? 'damage.toldOn.own' : 'damage.toldOn.hr'), value: <Told item={item} own={own} /> }] : []),
                ...(item.objection_deadline ? [{ label: t('damage.lastDay'), value: dates.civil(item.objection_deadline) }] : []),
                ...(item.court_deadline ? [{ label: t('damage.courtDay'), value: dates.civil(item.court_deadline) }] : []),
              ]}
            />
            {item.court_deadline ? <p className="text-sm text-muted-foreground">{t('damage.twoWays')}</p> : null}
            <Words label={t('damage.reason')} text={item.decision_reason} />
          </Part>
        ) : null}
        {item.objection ? (
          <Part title={t(own ? 'damage.objection.own' : 'damage.objection.title')}>
            <Facts
              lines={[
                { label: t('col.status'), value: t(`damage.objection.status.${item.objection.status}`) },
                { label: t('damage.objection.sentAt'), value: dates.instant(item.objection.submitted_at) },
              ]}
            />
            <Words label={t(own ? 'damage.objection.saidOwn' : 'damage.objection.said')} text={item.objection.text} />
            {item.objection.answer_reason ? (
              <Words label={item.objection.answered_at ? t('damage.objection.answerAt', { date: dates.instant(item.objection.answered_at) }) : t('damage.objection.answer')} text={item.objection.answer_reason} />
            ) : null}
          </Part>
        ) : null}
        {item.waive_reason ? (
          <Part title={t('damage.waived')}>
            <Words label={t('damage.reason')} text={item.waive_reason} />
          </Part>
        ) : null}
        <Papers item={item} own={own} onChanged={onChanged} />
        <Part title={t('damage.what')}>
          <Facts
            lines={[
              ...(own
                ? []
                : [
                    {
                      label: t('field.employee'),
                      value: (
                        <Link href={`${PEOPLE_PATHS.employee(item.employee_id)}?tab=custody`} className="text-primary underline-offset-4 hover:underline">
                          {directory.name(item.employee_id) || t('common.unknownEmployee')}
                        </Link>
                      ),
                    },
                  ]),
              { label: t('field.code'), value: <Ltr>{item.asset_code}</Ltr> },
              { label: t('damage.create.cost'), value: <Money halalas={item.estimated_cost} unit /> },
              { label: t('damage.openedAt'), value: dates.instant(item.created_at) },
            ]}
          />
          <Words label={t('damage.create.description')} text={item.description} />
        </Part>
      </div>
      {StepDialog ? (
        <StepDialog
          item={item}
          onClose={(stale) => {
            setStep(null);
            if (stale) reload();
          }}
          onSaved={(saved) => {
            setStep(null);
            setNotice(t(step === 'decide' ? (saved.status === 'CHARGED' ? 'damage.done.charged' : 'damage.done.notCharged') : `damage.done.${step}`));
            onChanged(saved);
          }}
        />
      ) : null}
    </>
  );
}

/** Where it stands in one or two sentences: what it means now, and what can happen next. */
function Situation({ item, own }: { item: DamageCase; own: boolean }) {
  const { t } = useCustodyTranslation();
  const dates = useDateFormatters();
  const stage = damageStageOf(item);
  const who = own ? 'own' : 'hr';
  const closed = stage === 'NOT_CHARGED' || stage === 'RECOVERED' || stage === 'WAIVED';
  return (
    <InlineMessage tone={closed ? 'success' : stage === 'NOT_TOLD' || (stage === 'CAN_OBJECT' && own) ? 'warning' : 'info'}>
      <p>{t(`damage.now.${who}.${stage}`, { date: item.objection_deadline ? dates.civil(item.objection_deadline) : '' })}</p>
      {!own && stage === 'OBJECTED' && !item.may_answer ? (
        <p className="mt-1">
          <SecondPersonNote />
        </p>
      ) : null}
    </InlineMessage>
  );
}

/** The day he was told and how, or that he was not told yet. */
function Told({ item, own }: { item: DamageCase; own: boolean }) {
  const { t } = useCustodyTranslation();
  const dates = useDateFormatters();
  if (!item.told_on) return <>{t('damage.toldOn.notYet')}</>;
  return (
    <>
      {dates.civil(item.told_on)}
      {item.told_via ? (
        <span className="block text-xs text-muted-foreground">{t(`damage.via.${own && item.told_via === 'OPENED' ? 'OPENED_OWN' : item.told_via}`)}</span>
      ) : null}
    </>
  );
}

/** Photos and papers: who decides adds them while the case is open or charged, and takes one away only before the decision. */
function Papers({ item, own, onChanged }: { item: DamageCase; own: boolean; onChanged: (item: DamageCase) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const manages = !own && can(PERMISSION.custodyDamageManage);
  const mayAdd = manages && (item.status === 'OPEN' || item.status === 'CHARGED');
  const mayRemove = manages && item.status === 'OPEN';
  if (!item.file_count && !mayAdd) return null;
  return (
    <Part title={t('damage.paper.title')}>
      <p className="text-sm text-muted-foreground">{t(own ? 'damage.paper.aboutOwn' : 'damage.paper.about')}</p>
      <RecordPapers
        ownerType={CASE_PAPER_OWNER_TYPE}
        ownerId={item.id}
        count={item.file_count}
        mayOpen
        mayAdd={mayAdd}
        mayRemove={mayRemove}
        title={t('damage.paper.of', { name: item.asset_name })}
        description={t(own ? 'damage.paper.aboutOwn' : mayRemove ? 'damage.paper.removes' : mayAdd ? 'damage.paper.addOnly' : 'damage.paper.closed')}
        field={t('damage.paper.title')}
        onClosed={() =>
          // Quietly: the page stays as it is, only the count changes.
          void callApi(() => custodyApi.getDamageCase(client, item.id)).then((outcome) => {
            if (outcome.ok) onChanged(outcome.data);
          })
        }
      />
    </Part>
  );
}

/** The amount, what is taken or paid of it, and when the salary is touched at the earliest. */
function MoneyPart({ item, own }: { item: DamageCase; own: boolean }) {
  const { t } = useCustodyTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const open = item.status === 'CHARGED';
  const untouched = item.deducted_amount === 0 && item.in_payroll === 0;
  const sum = (halalas: number) => <Money halalas={halalas} unit />;
  return (
    <Part title={t(own ? 'damage.money.titleOwn' : 'damage.money.title')}>
      <Facts
        lines={[
          { label: t('damage.money.due'), value: <strong>{sum(item.due_amount ?? 0)}</strong> },
          ...(item.charge_amount !== null && item.charge_amount !== item.due_amount ? [{ label: t('damage.money.first'), value: sum(item.charge_amount) }] : []),
          ...(item.deducted_amount > 0 ? [{ label: t('damage.money.deducted'), value: sum(item.deducted_amount) }] : []),
          ...(item.in_payroll > 0 ? [{ label: t('damage.money.inPayroll'), value: sum(item.in_payroll) }] : []),
          ...(item.paid_amount !== null
            ? [
                {
                  label: t('damage.money.paid'),
                  value: (
                    <>
                      {sum(item.paid_amount)}
                      {item.paid_on ? <span className="block text-xs text-muted-foreground">{dates.civil(item.paid_on)}</span> : null}
                      {item.payment_reference ? <span className="block text-xs text-muted-foreground">{item.payment_reference}</span> : null}
                    </>
                  ),
                },
              ]
            : []),
          { label: t('damage.money.remaining'), value: sum(item.remaining) },
        ]}
      />
      {!open ? null : item.recovery === 'DIRECT' ? (
        <p className="text-sm text-muted-foreground">{t(own ? 'damage.money.directOwn' : 'damage.money.direct')}</p>
      ) : (
        <ul className="flex list-disc flex-col gap-1 ps-5 text-sm text-muted-foreground">
          {untouched && item.deduct_from && damageStageOf(item) !== 'OBJECTED' ? (
            <li>{t(own ? 'damage.money.fromOwn' : 'damage.money.from', { month: monthLabel(item.deduct_from.slice(0, 7)) })}</li>
          ) : null}
          <li>{t('damage.effect.payrollCap')}</li>
        </ul>
      )}
    </Part>
  );
}

function Part({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <h2 id={id} className="font-semibold">
        {title}
      </h2>
      {children}
    </section>
  );
}

function Facts({ lines }: { lines: ReadonlyArray<{ label: string; value: ReactNode }> }) {
  return (
    <dl className="grid gap-x-8 gap-y-3 text-sm sm:grid-cols-2">
      {lines.map(({ label, value }) => (
        <div key={label}>
          <dt className="text-xs text-muted-foreground">{label}</dt>
          <dd className="wrap-anywhere">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

function Words({ label, text }: { label: string; text: string }) {
  return (
    <div className="text-sm">
      <h3 className="text-xs text-muted-foreground">{label}</h3>
      <p className="whitespace-pre-line wrap-anywhere">{text}</p>
    </div>
  );
}
