import { CheckIcon, UserPlusIcon } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { useGroupForm } from '../payGroups/groupForm';
import type { PayGroup } from '../payGroups/payGroupsModel';
import { useGroupName } from '../payGroups/PayGroupUi';
import { PlaceMemberDialog } from '../payGroups/PlaceMemberDialog';
import { PAYROLL_PATHS } from '../paths';
import { useLegalEntities } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';

const FORM_ID = 'new-pay-group';

/** `/payroll/runs/new-group`: the group itself, then its people. The group exists from the end of the first step. */
export function CreateGroupPage() {
  const { t } = usePayrollTranslation();
  const mayManage = usePermissions().can(PERMISSION.payrollRunManage);
  return mayManage ? <Steps /> : <DeniedState description={t('landing.create.denied')} />;
}

function Steps() {
  const entities = useLegalEntities();
  const { state, reload } = entities.load;
  // A group belongs to a legal entity: without their names there is nothing to choose from.
  return state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} /> : <StepsForm entities={entities} />;
}

function StepsForm({ entities }: { entities: ReturnType<typeof useLegalEntities> }) {
  const { t } = usePayrollTranslation();
  const [group, setGroup] = useState<PayGroup | null>(null);
  const [tried, setTried] = useState(0);
  const formRef = useRef<HTMLFormElement>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const form = useGroupForm({
    entities: entities.list.map(({ id }) => ({ id, name: entities.name(id) })),
    defaultEntity: '',
    onSaved: setGroup,
  });

  // A refused form takes the reader to what is missing; the next step starts at its heading.
  useEffect(() => {
    if (tried > 0) formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }, [tried]);
  useEffect(() => {
    if (group) headingRef.current?.focus();
  }, [group]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!form.saving && (await form.submit())) setTried((before) => before + 1);
  }

  return (
    <>
      <PageHeader
        path={[{ label: t('runPage.path'), href: PAYROLL_PATHS.runs }, { label: t('landing.create.title') }]}
        title={t('landing.create.title')}
        actions={
          group ? (
            <Button type="button" className="max-md:h-11" onClick={() => navigate(PAYROLL_PATHS.groupRuns(group.id))}>
              {t('landing.create.done')}
            </Button>
          ) : (
            <>
              <Button type="submit" form={FORM_ID} className="max-md:h-11" aria-disabled={form.saving || undefined} aria-busy={form.saving || undefined}>
                {t('landing.create.next')}
              </Button>
              <Button asChild variant="outline" className="max-md:h-11">
                <Link href={PAYROLL_PATHS.runs}>{t('landing.create.back')}</Link>
              </Button>
            </>
          )
        }
      />
      <Stepper names={[t('landing.create.info'), t('landing.create.people')]} current={group ? 1 : 0} />
      <div className="mx-auto max-w-120">
        {group ? (
          <PeopleStep group={group} entity={entities.name(group.legal_entity_id)} headingRef={headingRef} />
        ) : (
          <form id={FORM_ID} ref={formRef} noValidate onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
            <StepHead title={t('landing.create.infoTitle')} text={t('landing.create.infoText')} />
            {form.failure ? <SaveFailureMessage failure={form.failure} /> : null}
            {form.fields}
          </form>
        )}
      </div>
    </>
  );
}

function Stepper({ names, current }: { names: readonly string[]; current: number }) {
  const { t } = usePayrollTranslation();
  return (
    <ol aria-label={t('landing.create.steps')} className="mt-9 mb-9 flex flex-wrap items-center justify-center gap-2.5 border-b border-border pb-4.5">
      {names.map((name, index) => (
        <li key={name} aria-current={index === current ? 'step' : undefined} className="flex items-center gap-2.5 text-sm">
          {index > 0 ? <span className="h-0.5 w-10 bg-border" aria-hidden="true" /> : null}
          <span className="flex items-center gap-2">
            <span className={cn('inline-flex size-6.5 items-center justify-center rounded-badge text-control', index <= current ? 'bg-primary text-primary-foreground' : 'bg-chip-neutral')} aria-hidden={index < current || undefined}>
              {index < current ? <CheckIcon className="size-3.5" /> : index + 1}
            </span>
            <span className={index === current ? 'font-semibold' : 'text-muted-foreground'}>{name}</span>
            {index < current ? <span className="sr-only">({t('landing.create.stepDone')})</span> : null}
          </span>
        </li>
      ))}
    </ol>
  );
}

function StepHead({ title, text, headingRef }: { title: string; text: string; headingRef?: React.Ref<HTMLHeadingElement> }) {
  return (
    <div className="mb-2 text-center">
      <h2 ref={headingRef} tabIndex={headingRef ? -1 : undefined} className="text-xl font-semibold wrap-anywhere outline-none">{title}</h2>
      <p className="text-sm text-muted-foreground">{text}</p>
    </div>
  );
}

/** One employee at a time, each from the month chosen for him: the server has no list to send at once. */
function PeopleStep({ group, entity, headingRef }: { group: PayGroup; entity: string; headingRef: React.Ref<HTMLHeadingElement> }) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  const mayRead = usePermissions().can(PERMISSION.employeeRead);
  const [placed, setPlaced] = useState<readonly string[]>([]);
  const [placing, setPlacing] = useState(false);
  return (
    <div className="flex flex-col gap-4">
      <StepHead title={t('landing.create.peopleTitle', { group: groupName(group) })} text={t('landing.create.peopleText')} headingRef={headingRef} />
      <div role="status" className="text-sm">
        {placed.length === 0 ? (
          <p className="rounded-card border border-border px-4 py-6 text-center text-muted-foreground">{mayRead ? t('landing.create.nobody') : t('landing.create.noPeople')}</p>
        ) : (
          <ul className="divide-y divide-border rounded-card border border-border">
            {placed.map((message, index) => (
              <li key={index} className="px-4 py-3">{message}</li>
            ))}
          </ul>
        )}
      </div>
      {mayRead ? (
        <Button type="button" variant="outline" className="self-center max-md:h-11" aria-haspopup="dialog" onClick={() => setPlacing(true)}>
          <UserPlusIcon aria-hidden="true" />
          {t('landing.create.add')}
        </Button>
      ) : null}
      {placing ? (
        <PlaceMemberDialog
          group={group}
          entity={entity}
          onClose={() => setPlacing(false)}
          onPlaced={(message) => {
            setPlacing(false);
            setPlaced((before) => [...before, message]);
          }}
        />
      ) : null}
    </div>
  );
}
