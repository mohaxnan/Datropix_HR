import { ArrowRightIcon, FileTextIcon, PencilIcon, PlusIcon, PrinterIcon, Trash2Icon, UserMinusIcon, UserXIcon } from 'lucide-react';
import { Tabs } from 'radix-ui';
import { type FormEvent, type ReactNode, Suspense, lazy, useRef, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { EOS_PATHS } from '@/modules/eos/paths';
import { ExitCasesLink } from '@/modules/eos/exit/ExitCasesLink';
import { ExitFileAction } from '@/modules/eos/exit/ExitFileAction';
import { HirePapers } from '@/modules/prehire/HirePapers';
import { useMyEmployee } from '@/modules/time/timeUi';
import { ContractDialog, useMoney } from './ContractDialog';
import { DocumentDialog } from './DocumentDialog';
import { ContactLine } from './file/ContactLine';
import { ContactDialog } from './file/contactDialogs';
import { fileApi } from './file/fileApi';
import { FileOverview, type FileSection } from './file/FileOverview';
import { PrivateParts } from './file/PrivateParts';
import { QualificationsTab } from './file/QualificationsTab';
import { SummaryDialog } from './file/SummaryDialog';
import { EmployeeFieldsTab } from './fields/EmployeeFieldsTab';
import { FormDialog } from './FormDialog';
import { DecisionPapers, papersOfSavedContract } from './job/DecisionPapers';
import { EndTermsBlock } from './reviews/EndTermsBlock';
import { jobApi } from './job/jobApi';
import { JobTab } from './job/JobTab';
import { HistoryTab } from './job/HistoryTab';
import { nationalityName } from './nationalities';
import { peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import type { Contract, Employee, IdentityDocument } from './peopleTypes';
import { DetailList, EmployeeStatusBadge, ExpiryBadge, Ltr, NotSet, masked, tdClasses, thClasses, useBilingual } from './peopleUi';
import { usePeopleTranslation } from './usePeopleTranslation';

const tabTriggerClasses =
  'inline-flex h-(--control-height) shrink-0 items-center border-b-2 border-transparent px-4 text-sm font-medium text-muted-foreground outline-none transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background data-[state=active]:border-primary data-[state=active]:text-foreground';

const TABS = ['overview', 'personal', 'job', 'attendance', 'leave', 'fields', 'qualifications', 'documents', 'contract', 'pay', 'custody', 'discipline', 'history'] as const;

// The pay / custody / discipline tabs are other modules' screens: their own chunks, loaded when the tab opens.
const PayTab = lazy(() => import('@/modules/payroll/PayTab').then((module) => ({ default: module.PayTab })));
// His loans (T-0279 S3): the list of the loans module and the drawer of the run, their own chunk.
const EmployeeLoans = lazy(() => import('@/modules/loans/file/EmployeeLoans').then((module) => ({ default: module.EmployeeLoans })));
// Where his salary goes and his GOSI facts (T-0244 S8): read when the Pay tab opens, its own chunk.
const PayrollDetailsSection = lazy(() =>
  import('./payrollDetails/PayrollDetailsSection').then((module) => ({ default: module.PayrollDetailsSection })),
);
const CustodyTab = lazy(() =>
  import('@/modules/custody/EmployeeCustody').then((module) => ({ default: module.EmployeeCustodyTab })),
);
const DisciplineTab = lazy(() =>
  import('@/modules/discipline/ViolationsPages').then((module) => ({ default: module.EmployeeDisciplineTab })),
);
// Where he may check in himself (T-0242 W1): the attendance module's panel, its own chunk.
const AttendanceTab = lazy(() =>
  import('./file/attendancePunchPolicy').then((module) => ({ default: module.EmployeePunchPolicy })),
);
// His annual leave entitlement (T-0252 S1) and leave year (S3): the leave module's tab, its own chunk.
const LeaveTab = lazy(() => import('@/modules/leave/EmployeeLeaveTab').then((module) => ({ default: module.EmployeeLeaveTab })));
type Tab = (typeof TABS)[number];

/** The tab named by `?tab=` when it is one of ours. */
export function initialTab(search: string): Tab {
  const asked = new URLSearchParams(search).get('tab');
  // `org` was the name of this tab before T-0200.
  const wanted = asked === 'org' ? 'job' : asked;
  return TABS.find((tab) => tab === wanted) ?? 'overview';
}

const linkClasses = 'rounded-input text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring';

/** `/people/employees/<id>` — one employee's record in tabs; each tab loads on its own. */
export function EmployeeProfilePage({ id }: { id: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const me = useMyEmployee();
  const { can } = usePermissions();
  const dates = useDateFormatters();
  const { pick, other, otherLang } = useBilingual();
  const { state, reload, setData } = useApiLoad(() => peopleApi.getEmployee(client, id), [client, id]);
  const contact = useApiLoad(() => fileApi.getContact(client, id), [client, id]);
  // `?tab=documents` etc. opens that tab (links from notifications); anything else → the summary.
  const search = useLocationSearch();
  const [tab, setTab] = useState<Tab>(() => initialTab(search));
  const [deactivating, setDeactivating] = useState(false);
  const [editingContact, setEditingContact] = useState(false);
  const [printing, setPrinting] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const tabsRef = useRef<HTMLDivElement>(null);

  /** From the summary to a section: its tab gets the focus, so reading goes on from there. */
  function openSection(section: FileSection) {
    setTab(section);
    requestAnimationFrame(() => tabsRef.current?.querySelector<HTMLElement>('[role="tab"][data-state="active"]')?.focus());
  }

  const back = (
    <Link href={PEOPLE_PATHS.employees} className={cn('mb-4 inline-flex items-center gap-1 text-sm', linkClasses)}>
      {/* The arrow points "back" in reading order: right in Arabic, left in English. */}
      <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
      {t('profile.backToList')}
    </Link>
  );

  if (state.status === 'loading') return <LoadingState lines={6} />;
  if (state.status === 'failed') {
    return (
      <>
        {back}
        {state.failure.code === 'NOT_FOUND' ? (
          <EmptyState icon={UserXIcon} title={t('profile.notFoundTitle')} description={t('profile.notFound')} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        )}
      </>
    );
  }
  const employee = state.data;
  const name = pick(employee.full_name_ar, employee.full_name_en);
  const mayWrite = can(PERMISSION.employeeWrite);
  // Not known yet counts as his own file: nobody opens his own exit case.
  const self = me.state.status === 'loading' || (me.state.status === 'ready' && me.state.data.employee_id === id);
  const mayReadLeave = can(PERMISSION.leaveRead) || can(PERMISSION.leaveManage);
  const shown = (key: Tab) => (key !== 'attendance' || can(PERMISSION.timeAttendanceRead)) && (key !== 'leave' || mayReadLeave);
  // Nobody adds or removes papers in his own file; the server refuses it too.
  const mayChangePapers = mayWrite && !(me.state.status === 'ready' && me.state.data.employee_id === id);
  const printButton = (
    <Button
      variant="outline"
      onClick={() => {
        setNotice(null);
        setPrinting(true);
      }}
    >
      <PrinterIcon aria-hidden="true" />
      {t('summary.action')}
    </Button>
  );
  const actions = mayWrite ? (
    <>
      {printButton}
      <Button asChild variant="outline">
        <Link href={PEOPLE_PATHS.editEmployee(employee.id)}>
          <PencilIcon aria-hidden="true" />
          {t('common.edit')}
        </Link>
      </Button>
      {employee.status === 'ACTIVE' ? (
        <Button variant="outline" onClick={() => setDeactivating(true)}>
          <UserMinusIcon aria-hidden="true" />
          {t('profile.deactivate.action')}
        </Button>
      ) : null}
    </>
  ) : (
    printButton
  );

  return (
    <>
      {back}
      <PageHeader
        title={name}
        subtitle={
          <span className="flex flex-wrap items-center gap-2">
            <bdi lang={otherLang}>{other(employee.full_name_ar, employee.full_name_en)}</bdi>
            <span aria-hidden="true">·</span>
            <Ltr>{employee.employee_code}</Ltr>
            <EmployeeStatusBadge status={employee.status} />
            {employee.end_date ? <span>{t('profile.endedOn', { date: dates.civil(employee.end_date) })}</span> : null}
          </span>
        }
        actions={
          <>
            {actions}
            <ExitFileAction
              employeeId={employee.id}
              active={employee.status === 'ACTIVE'}
              self={self}
            />
            <ExitCasesLink missing />
          </>
        }
      />
      <div role="status" aria-live="polite">
        {notice ? (
          <InlineMessage tone="success" className="mb-4">
            {notice}
          </InlineMessage>
        ) : null}
      </div>
      <ContactLine
        state={contact.state}
        reload={contact.reload}
        onEdit={mayWrite ? () => setEditingContact(true) : undefined}
      />
      <Tabs.Root ref={tabsRef} value={shown(tab) ? tab : 'overview'} onValueChange={(value) => setTab(value as Tab)}>
        <Tabs.List aria-label={t('profile.tabs')} className="mb-6 flex gap-1 overflow-x-auto border-b border-border">
          {TABS.filter(shown).map((key) => (
            <Tabs.Trigger key={key} value={key} className={tabTriggerClasses}>
              {t(`profile.tab.${key}`)}
            </Tabs.Trigger>
          ))}
        </Tabs.List>
        <Tabs.Content value="overview" className={cn('rounded-card', focusRingClasses)}>
          <FileOverview
            employeeId={employee.id}
            mayWrite={mayWrite}
            onOpen={openSection}
          />
        </Tabs.Content>
        <Tabs.Content value="personal" className={cn('flex flex-col gap-8 rounded-card', focusRingClasses)}>
          <PersonalTab employee={employee} />
          <PrivateParts employeeId={employee.id} />
        </Tabs.Content>
        <Tabs.Content value="job" className={cn('rounded-card', focusRingClasses)}>
          <LoadedJobTab employee={employee} mayWrite={mayWrite} mayChangePapers={mayChangePapers} />
        </Tabs.Content>
        {can(PERMISSION.timeAttendanceRead) ? (
          <Tabs.Content value="attendance" className={cn('rounded-card', focusRingClasses)}>
            <Suspense fallback={<LoadingState lines={4} />}>
              <AttendanceTab employeeId={employee.id} />
            </Suspense>
          </Tabs.Content>
        ) : null}
        {mayReadLeave ? (
          <Tabs.Content value="leave" className={cn('rounded-card', focusRingClasses)}>
            <Suspense fallback={<LoadingState lines={4} />}>
              <LeaveTab
                employee={{
                  id: employee.id,
                  name,
                  hireDate: employee.hire_date,
                  endDate: employee.end_date,
                  active: employee.status === 'ACTIVE',
                  self: me.state.status === 'ready' && me.state.data.employee_id === id,
                }}
              />
            </Suspense>
          </Tabs.Content>
        ) : null}
        {/* The company's own fields (T-0238): loaded when the tab opens, as reading personal ones is audited. */}
        <Tabs.Content value="fields" className={cn('rounded-card', focusRingClasses)}>
          <EmployeeFieldsTab employeeId={employee.id} />
        </Tabs.Content>
        <Tabs.Content value="qualifications" className={cn('rounded-card', focusRingClasses)}>
          <LoadedQualificationsTab employeeId={employee.id} mayWrite={mayWrite} />
        </Tabs.Content>
        <Tabs.Content value="documents" className={cn('rounded-card', focusRingClasses)}>
          <div className="flex flex-col gap-6">
            <DocumentsTab employeeId={employee.id} mayWrite={mayWrite} />
            {/* T-0264 S2: the papers he brought with his pre-hire file. */}
            <HirePapers employeeId={employee.id} />
          </div>
        </Tabs.Content>
        <Tabs.Content value="contract" className={cn('rounded-card', focusRingClasses)}>
          <ContractTab employee={employee} mayWrite={mayWrite} mayChangePapers={mayChangePapers} />
        </Tabs.Content>
        <Tabs.Content value="pay" className={cn('rounded-card', focusRingClasses)}>
          <Suspense fallback={<LoadingState lines={4} />}>
            <div className="flex flex-col gap-6">
              <PayrollDetailsSection employeeId={employee.id} saudi={employee.nationality === 'SAU'} />
              <PayTab employee={{ id: employee.id, legal_entity_id: employee.legal_entity_id, name, code: employee.employee_code }} />
              <EmployeeLoans key={employee.id} person={{ id: employee.id, full_name_ar: employee.full_name_ar, full_name_en: employee.full_name_en, employee_code: employee.employee_code, active: employee.status === 'ACTIVE' }} />
            </div>
          </Suspense>
        </Tabs.Content>
        <Tabs.Content value="custody" className={cn('rounded-card', focusRingClasses)}>
          <Suspense fallback={<LoadingState lines={4} />}>
            <CustodyTab employeeId={employee.id} />
          </Suspense>
        </Tabs.Content>
        <Tabs.Content value="discipline" className={cn('rounded-card', focusRingClasses)}>
          <Suspense fallback={<LoadingState lines={4} />}>
            <DisciplineTab employeeId={employee.id} />
          </Suspense>
        </Tabs.Content>
        <Tabs.Content value="history" className={cn('rounded-card', focusRingClasses)}>
          <HistoryTab employeeId={employee.id} mayChangePapers={mayChangePapers} />
        </Tabs.Content>
      </Tabs.Root>
      {editingContact && contact.state.status === 'ready' ? (
        <ContactDialog
          employeeId={employee.id}
          contact={contact.state.data}
          onClose={() => setEditingContact(false)}
          onSaved={(saved) => {
            setEditingContact(false);
            contact.setData(saved);
            setNotice(t('file.saved'));
          }}
        />
      ) : null}
      {printing ? (
        <SummaryDialog
          employee={{ id: employee.id, code: employee.employee_code, name }}
          onClose={() => setPrinting(false)}
          onDone={() => {
            setPrinting(false);
            setNotice(t('summary.done'));
          }}
        />
      ) : null}
      {deactivating ? (
        <DeactivateDialog
          employee={employee}
          caseForm={can(PERMISSION.eosExitManage) && !self ? EOS_PATHS.newExitCase(employee.id) : null}
          onClose={() => setDeactivating(false)}
          onDone={(updated) => {
            setDeactivating(false);
            setData(updated);
            setNotice(t('profile.deactivate.done'));
          }}
        />
      ) : null}
    </>
  );
}

function LoadedJobTab(props: { employee: Employee; mayWrite: boolean; mayChangePapers: boolean }) {
  const client = useApiClient();
  const changes = useApiLoad(() => jobApi.listChanges(client, props.employee.id), [client, props.employee.id]);
  return <JobTab {...props} state={changes.state} reload={changes.reload} />;
}

function LoadedQualificationsTab(props: { employeeId: string; mayWrite: boolean }) {
  const client = useApiClient();
  const qualifications = useApiLoad(() => fileApi.listQualifications(client, props.employeeId), [client, props.employeeId]);
  return <QualificationsTab {...props} state={qualifications.state} reload={qualifications.reload} />;
}

function DeactivateDialog({
  employee,
  caseForm,
  onClose,
  onDone,
}: {
  employee: Employee;
  /** Where an exit case is opened instead; null for who may not. */
  caseForm: string | null;
  onClose: () => void;
  onDone: (employee: Employee) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const { pick } = useBilingual();
  const [endDate, setEndDate] = useState(today);
  const [reason, setReason] = useState('');
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      peopleApi.deactivateEmployee(client, employee.id, { end_date: endDate, reason: reason.trim() || null }),
    );
    setSaving(false);
    if (outcome.ok) onDone(outcome.data);
    else setFailure(outcome.failure);
  }

  const dateError = failure?.details.find((d) => d.field === 'end_date');
  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.cancel')}>
        <DialogTitle>{t('profile.deactivate.title', { name: pick(employee.full_name_ar, employee.full_name_en) })}</DialogTitle>
        <DialogDescription>
          {t('profile.deactivate.description')}
          {caseForm ? (
            <>
              {' '}
              <Link href={caseForm} className="text-primary underline underline-offset-4">
                {t('profile.deactivate.toCase')}
              </Link>
            </>
          ) : null}
        </DialogDescription>
        <form onSubmit={(event) => void onSubmit(event)} className="flex flex-col gap-4">
          {failure && !dateError ? <SaveFailureMessage failure={failure} /> : null}
          <Field
            label={t('profile.deactivate.endDate')}
            required
            error={dateError ? t('form.error.date') : undefined}
          >
            {(control) => (
              <Input {...control} type="date" required value={endDate} onChange={(e) => setEndDate(e.target.value)} />
            )}
          </Field>
          <Field label={t('profile.deactivate.reason')}>
            {(control) => <Input {...control} maxLength={200} value={reason} onChange={(e) => setReason(e.target.value)} />}
          </Field>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose} disabled={saving}>
              {t('common.cancel')}
            </Button>
            <Button type="submit" variant="destructive" disabled={saving || !endDate}>
              {saving ? t('common.saving') : t('profile.deactivate.confirm')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function PersonalTab({ employee }: { employee: Employee }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { locale } = useBilingual();
  const nationality = (code: string) => nationalityName(code, locale);
  return (
    <DetailList
      items={[
        { label: t('profile.field.nameAr'), value: <bdi lang="ar">{employee.full_name_ar}</bdi> },
        { label: t('profile.field.nameEn'), value: <bdi lang="en">{employee.full_name_en}</bdi> },
        { label: t('profile.field.gender'), value: t(`gender.${employee.gender}`) },
        { label: t('profile.field.birthDate'), value: employee.birth_date ? dates.recorded(employee.birth_date) : null },
        { label: t('profile.field.nationality'), value: nationality(employee.nationality) },
        { label: t('profile.field.mobile'), value: employee.mobile ? <Ltr>{employee.mobile}</Ltr> : null },
        employee.iqama_number && !employee.national_id
          ? { label: t('profile.field.iqama'), value: masked(employee.iqama_number) }
          : { label: t('profile.field.nationalId'), value: masked(employee.national_id) },
        { label: t('profile.field.passport'), value: masked(employee.passport_number) },
        { label: t('profile.field.iban'), value: masked(employee.iban) },
        { label: t('profile.field.hireDate'), value: dates.civil(employee.hire_date) },
        { label: t('profile.field.endDate'), value: employee.end_date ? dates.civil(employee.end_date) : null },
      ]}
    />
  );
}

/** A tab's own action row (e.g. "Add document") and its result message, announced politely. */
function TabToolbar({ action, notice }: { action: ReactNode; notice: string | null }) {
  return (
    <div className="mb-4 flex flex-col gap-3">
      {action ? <div className="flex flex-wrap justify-end gap-2">{action}</div> : null}
      <div role="status" aria-live="polite">
        {notice ? <InlineMessage tone="success">{notice}</InlineMessage> : null}
      </div>
    </div>
  );
}

type DocumentEdit = { kind: 'add' } | { kind: 'edit'; document: IdentityDocument } | { kind: 'delete'; document: IdentityDocument };

function DocumentsTab({ employeeId, mayWrite }: { employeeId: string; mayWrite: boolean }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const { state, reload } = useApiLoad(() => peopleApi.listDocuments(client, employeeId), [client, employeeId]);
  const [editing, setEditing] = useState<DocumentEdit | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const done = (message: string) => {
    setEditing(null);
    setNotice(message);
    reload();
  };
  const dialogs =
    editing?.kind === 'delete' ? (
      <DeleteDocumentDialog
        employeeId={employeeId}
        document={editing.document}
        onClose={() => setEditing(null)}
        onDeleted={() => done(t('docForm.deleted'))}
      />
    ) : editing ? (
      <DocumentDialog
        employeeId={employeeId}
        document={editing.kind === 'edit' ? editing.document : null}
        onClose={() => setEditing(null)}
        onSaved={() => done(t(editing.kind === 'edit' ? 'docForm.updated' : 'docForm.created'))}
      />
    ) : null;
  const toolbar = (
    <TabToolbar
      notice={notice}
      action={
        mayWrite ? (
          <Button variant="outline" onClick={() => setEditing({ kind: 'add' })}>
            <PlusIcon aria-hidden="true" />
            {t('docForm.add')}
          </Button>
        ) : null
      }
    />
  );

  if (state.status === 'loading') return <LoadingState lines={3} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />;
  if (state.data.items.length === 0) {
    return (
      <>
        {toolbar}
        <EmptyState icon={FileTextIcon} title={t('profile.docs.emptyTitle')} description={t('profile.docs.empty')} headingLevel={2} />
        {dialogs}
      </>
    );
  }
  return (
    <>
      {toolbar}
      <div
        className={cn('overflow-x-auto rounded-card border border-border', focusRingClasses)}
        role="region"
        aria-label={t('profile.docs.caption')}
        tabIndex={0}
      >
        <table className="w-full text-sm">
          <caption className="sr-only">{t('profile.docs.caption')}</caption>
          <thead className="bg-muted text-muted-foreground">
            <tr>
              <th scope="col" className={thClasses}>{t('profile.docs.type')}</th>
              <th scope="col" className={thClasses}>{t('profile.docs.number')}</th>
              <th scope="col" className={thClasses}>{t('profile.docs.issue')}</th>
              <th scope="col" className={thClasses}>{t('profile.docs.expiry')}</th>
              <th scope="col" className={thClasses}>{t('profile.docs.state')}</th>
              <th scope="col" className={thClasses}>{t('profile.docs.place')}</th>
              {mayWrite ? (
                <th scope="col" className={thClasses}>
                  <span className="sr-only">{t('docForm.actions')}</span>
                </th>
              ) : null}
            </tr>
          </thead>
          <tbody>
            {state.data.items.map((doc) => {
              const type = t(`docType.${doc.document_type}`);
              return (
                <tr key={doc.id} className="border-t border-border">
                  <th scope="row" className={thClasses}>{type}</th>
                  <td className={tdClasses}>{masked(doc.number)}</td>
                  <td className={cn(tdClasses, 'whitespace-nowrap')}>{doc.issue_date ? dates.recorded(doc.issue_date) : <NotSet />}</td>
                  <td className={cn(tdClasses, 'whitespace-nowrap')}>
                    {doc.expiry_date ? dates.recorded(doc.expiry_date) : <NotSet />}
                  </td>
                  <td className={tdClasses}>
                    <ExpiryBadge expiry={doc.expiry_date?.gregorian ?? null} today={today} />
                  </td>
                  <td className={tdClasses}>{doc.issue_place ?? <NotSet />}</td>
                  {mayWrite ? (
                    <td className={cn(tdClasses, 'whitespace-nowrap')}>
                      <div className="flex gap-1">
                        <Button variant="ghost" size="sm" onClick={() => setEditing({ kind: 'edit', document: doc })}>
                          <PencilIcon aria-hidden="true" />
                          {t('common.edit')}{' '}
                          <span className="sr-only">{type}</span>
                        </Button>
                        <Button variant="ghost" size="sm" onClick={() => setEditing({ kind: 'delete', document: doc })}>
                          <Trash2Icon aria-hidden="true" />
                          {t('docForm.delete')}{' '}
                          <span className="sr-only">{type}</span>
                        </Button>
                      </div>
                    </td>
                  ) : null}
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {dialogs}
    </>
  );
}

function DeleteDocumentDialog({
  employeeId,
  document,
  onClose,
  onDeleted,
}: {
  employeeId: string;
  document: IdentityDocument;
  onClose: () => void;
  onDeleted: () => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function submit() {
    setSaving(true);
    setFailure(null);
    // 204 has no body: success is the status alone.
    const outcome = await callApi(async () => {
      const result = await peopleApi.deleteDocument(client, employeeId, document.id);
      return { ...result, data: result.response.ok ? true : undefined };
    });
    setSaving(false);
    if (outcome.ok) onDeleted();
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={t('docForm.deleteTitle', { type: t(`docType.${document.document_type}`) })}
      description={t('docForm.deleteDescription')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('docForm.delete')}
      submitVariant="destructive"
    />
  );
}

function ContractTab({ employee, mayWrite, mayChangePapers }: { employee: Employee; mayWrite: boolean; mayChangePapers: boolean }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const money = useMoney();
  const employeeId = employee.id;
  const { state, reload } = useApiLoad(() => peopleApi.listContracts(client, employeeId), [client, employeeId]);
  const [editing, setEditing] = useState<{ contract: Contract | null } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  /** The history line the last save wrote: the paper of the decision belongs to it (T-0208). */
  const [decided, setDecided] = useState<string | null>(null);

  const dialog = editing ? (
    <ContractDialog
      employeeId={employeeId}
      contract={editing.contract}
      defaultStart={employee.hire_date}
      saudi={employee.nationality === 'SAU'}
      onClose={() => setEditing(null)}
      onSaved={(saved) => {
        setNotice(t(editing.contract ? 'contractForm.updated' : 'contractForm.created'));
        setDecided(saved.history_event_id ?? null);
        setEditing(null);
        reload();
      }}
    />
  ) : null;
  const toolbar = (
    <>
      <TabToolbar
        notice={notice}
        action={
          mayWrite ? (
            <Button variant="outline" onClick={() => setEditing({ contract: null })}>
              <PlusIcon aria-hidden="true" />
              {t('contractForm.add')}
            </Button>
          ) : null
        }
      />
      {decided && mayChangePapers ? (
        <InlineMessage tone="info" className="mb-4 flex flex-col gap-2">
          <p>{t('decision.afterContract')}</p>
          <DecisionPapers papers={papersOfSavedContract(decided)} mayChange of={t('decision.contract')} onClosed={() => setDecided(null)} />
        </InlineMessage>
      ) : null}
    </>
  );

  if (state.status === 'loading') return <LoadingState lines={3} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />;
  if (state.data.items.length === 0) {
    return (
      <>
        {toolbar}
        <EmptyState
          icon={FileTextIcon}
          title={t('profile.contract.emptyTitle')}
          description={t('profile.contract.empty')}
          headingLevel={2}
        />
        {dialog}
      </>
    );
  }
  return (
    <div className="flex flex-col gap-6">
      {toolbar}
      {dialog}
      {state.data.items.map((contract) => (
        <section key={contract.id} className="flex flex-col gap-4 rounded-card border border-border p-4">
          {mayWrite ? (
            <div className="flex justify-end">
              <Button variant="ghost" size="sm" onClick={() => setEditing({ contract })}>
                <PencilIcon aria-hidden="true" />
                {t('contractForm.edit', { date: dates.civil(contract.start_date) })}
              </Button>
            </div>
          ) : null}
          <DetailList
            items={[
              { label: t('profile.contract.type'), value: t(`contractType.${contract.contract_type}`) },
              { label: t('profile.contract.start'), value: dates.civil(contract.start_date) },
              { label: t('profile.contract.end'), value: contract.end_date ? dates.civil(contract.end_date) : null },
              {
                label: t('profile.contract.probationEnd'),
                value: contract.probation_end_date ? dates.civil(contract.probation_end_date) : null,
              },
              { label: t('profile.contract.employmentKind'), value: t(`employmentKind.${contract.employment_kind ?? 'FULL_TIME'}`) },
              { label: t('profile.contract.weeklyHours'), value: contract.weekly_hours },
              { label: t('profile.contract.workDays'), value: contract.work_days_per_week ?? null },
              { label: t('profile.contract.eos'), value: t(contract.eos_applies === false ? 'profile.contract.eosNo' : 'profile.contract.eosYes') },
              { label: t('profile.contract.basic'), value: money(contract.basic_salary) },
              { label: t('profile.contract.housing'), value: money(contract.housing_allowance) },
              { label: t('profile.contract.other'), value: money(contract.other_allowances) },
              { label: t('profile.contract.total'), value: <strong>{money(contract.total_salary)}</strong> },
            ]}
          />
          {/* Until the EOS calculation reads eos_applies (q788-5, T-0116 u822-21): say so under every contract. */}
          <p className="text-sm text-muted-foreground">{t('profile.contract.eosNotUsed')}</p>
          {/* The server's comparison with the legal entity's usual day (T-0244 S8): a warning, never a refusal. */}
          {contract.hours_warning ? (
            <InlineMessage tone="warning" role="status">
              {t(`contractForm.warning.${contract.hours_warning}`)}
            </InlineMessage>
          ) : null}
          <EndTermsBlock employeeId={employeeId} contract={contract} mayWrite={mayChangePapers} />
        </section>
      ))}
    </div>
  );
}
