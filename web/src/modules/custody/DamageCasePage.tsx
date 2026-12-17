import { SearchXIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { Link, usePathname } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Ltr, Notice } from '@/modules/approvals/approvalsUi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useEmployeeDirectory, useMonthLabel, useMyEmployee } from '@/modules/time/timeUi';
import { AnswerDialog, CorrectCaseDialog, DecideDialog, ObjectDialog, PaymentDialog, SecondPersonNote, TakeBackDialog, WaiveDialog } from './DamageDialogs';
import { custodyApi } from './custodyApi';
import type { DamageCase } from './custodyTypes';
import { Money } from './custodyUi';
import { damageStageOf } from './damageModel';
import { DamageBadge } from './damageUi';
import { CUSTODY_PATHS } from './paths';
import { useCustodyTranslation } from './useCustodyTranslation';

/** `/custody/damage-cases/<id>` */
export function DamageCaseRoutePage() {
  const id = usePathname().replace(/\/+$/, '').split('/').pop() ?? '';
  return <DamageCasePage key={id} id={id} />;
}

/**
 * One damaged, lost or incomplete item: what happened, what was decided and why, the money, the objection and its
 * answer. The employee reads the same case in words meant for him; nobody acts on a case of his own as HR.
 */
export function DamageCasePage({ id }: { id: string }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const me = useMyEmployee();
  const { state, reload, setData } = useApiLoad(() => custodyApi.getDamageCase(client, id), [client, id]);
  const myId = me.state.status === 'ready' ? me.state.data.employee_id : null;
  const own = state.status === 'ready' && state.data.employee_id === myId;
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
  if (state.status === 'loading' || me.state.status === 'loading') return <LoadingState lines={8} />;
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
  return (
    <>
      {back}
      <Case item={state.data} own={own} reload={reload} onChanged={setData} />
    </>
  );
}

type Step = 'correct' | 'decide' | 'answer' | 'waive' | 'pay' | 'object' | 'takeBack';
const DIALOGS = { correct: CorrectCaseDialog, decide: DecideDialog, answer: AnswerDialog, waive: WaiveDialog, pay: PaymentDialog, object: ObjectDialog, takeBack: TakeBackDialog };

/** What can be done now, the main step first. */
function stepsOf(item: DamageCase, own: boolean): Step[] {
  const stage = damageStageOf(item);
  if (own) return stage === 'CAN_OBJECT' ? ['object'] : stage === 'OBJECTED' ? ['takeBack'] : [];
  if (stage === 'UNDECIDED') return ['decide', 'correct'];
  if (stage === 'OBJECTED') return ['answer', 'waive'];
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
                ...(item.objection_deadline ? [{ label: t('damage.lastDay'), value: dates.civil(item.objection_deadline) }] : []),
                { label: t('damage.decidedAt'), value: dates.instant(item.decided_at) },
              ]}
            />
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
    <InlineMessage tone={closed ? 'success' : stage === 'CAN_OBJECT' && own ? 'warning' : 'info'}>
      <p>{t(`damage.now.${who}.${stage}`, { date: item.objection_deadline ? dates.civil(item.objection_deadline) : '' })}</p>
      {!own && stage === 'OBJECTED' ? (
        <p className="mt-1">
          <SecondPersonNote />
        </p>
      ) : null}
    </InlineMessage>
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
