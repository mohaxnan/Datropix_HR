import { Fragment, type ReactNode, Suspense, createContext, lazy, useContext, useMemo } from 'react';
import { Link, navigate } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { disciplineApi } from '@/modules/discipline/disciplineApi';
import { custodyApi } from '@/modules/custody/custodyApi';
import { CUSTODY_PATHS } from '@/modules/custody/paths';
import { DISCIPLINE_PATHS } from '@/modules/discipline/paths';
import { EOS_PATHS } from '@/modules/eos/paths';
import { lettersApi } from '@/modules/letters/lettersApi';
import { loansApi } from '@/modules/loans/loansApi';
import { LOANS_PATHS } from '@/modules/loans/paths';
import type { LoanConsentCheck, LoanStage } from '@/modules/loans/loanTypes';
import { type SeverityRead, useSeverities } from '@/modules/discipline/severities';
import { formatSar } from '@/modules/payroll/payrollModel';
import { useDuration, useMonthLabel } from '@/modules/time/timeUi';
import type { ApprovalRequest } from './approvalsTypes';
import { Ltr, useMyMembershipId, usePick } from './approvalsUi';
import { sentFor, useIsAboutMe } from './forWhom';
import { type FactRow, type FactValue, readFacts } from './requestFacts';
import { useApprovalsTranslation } from './useApprovalsTranslation';

/** With the words of the loans: they load only with a loan that needs a consent. */
const LoanConsentNote = lazy(() => import('@/modules/loans/LoanConsent').then((module) => ({ default: module.LoanConsentNote })));

/** Writes a fact as a person reads it: riyals, a month in words, a date, a name. */
function useFactText() {
  const { t } = useApprovalsTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const duration = useDuration();
  const pick = usePick();
  return (value: Exclude<FactValue, { kind: 'violation' | 'severity' }>): ReactNode => {
    switch (value.kind) {
      case 'money':
        return (
          <span className="whitespace-nowrap tabular-nums">
            <bdi dir="ltr">{formatSar(value.halalas)}</bdi> {t('fact.sar')}
          </span>
        );
      case 'count':
        return <span className="tabular-nums">{value.n}</span>;
      case 'percent':
        return <bdi dir="ltr">{value.percent}%</bdi>;
      case 'month':
        return monthLabel(value.month);
      case 'months':
        return value.months.map(monthLabel).join(t('fact.separator'));
      case 'date':
        return dates.civil(value.date);
      case 'hours':
        return (
          <span className="whitespace-nowrap">
            <Ltr>{value.from}</Ltr> – <Ltr>{value.to}</Ltr>
          </span>
        );
      case 'minutes':
        return duration(value.minutes);
      case 'monthMinutes': {
        if (value.limit === null) return duration(value.minutes);
        const numbers = { total: duration(value.minutes), limit: duration(value.limit) };
        return t(value.minutes > value.limit ? 'fact.monthOver' : 'fact.monthOfLimit', numbers);
      }
      case 'name':
        return pick(value.ar, value.en);
      case 'text':
        return value.text;
      case 'names':
        return value.keys.map((key) => t(`fact.value.${key}`)).join(t('fact.separator'));
    }
  };
}

/** The violation's own name (never its code): of the recorded one, for a reader of the violations, or of a report, for who has a part in it. */
function ViolationName({ id, reported = false }: { id: string; reported?: boolean }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const { state } = useApiLoad<{ violation_name_ar: string | null; violation_name_en: string | null }>(
    () => (reported ? disciplineApi.getReport(client, id) : disciplineApi.get(client, id)),
    [client, id, reported],
  );
  if (state.status === 'loading') return <span className="text-muted-foreground">{t('fact.loading')}</span>;
  if (state.status === 'failed') return <>{t('fact.noName')}</>;
  return <>{pick(state.data.violation_name_ar ?? '', state.data.violation_name_en ?? '') || t('fact.noName')}</>;
}

const READS_SEVERITIES = [PERMISSION.disciplineRead, PERMISSION.disciplineRecord, PERMISSION.disciplineReport] as const;

const SharedSeverities = createContext<SeverityRead | undefined>(undefined);

/** Around a list of requests: the severities are read once for all of its rows, with the first that names one (q1204-4). */
export function SeveritiesOnce({ children }: { children: ReactNode }) {
  const client = useApiClient();
  const read = useMemo<SeverityRead>(() => {
    let held: ReturnType<SeverityRead> | null = null;
    return () => {
      if (held) return held;
      const asked = disciplineApi.listSeverities(client);
      held = asked;
      // A failed reading is not kept: a row that comes later asks again.
      const forget = () => {
        held = null;
      };
      void asked.then(({ data }) => (data ? undefined : forget()), forget);
      return asked;
    };
  }, [client]);
  return <SharedSeverities.Provider value={read}>{children}</SharedSeverities.Provider>;
}

/** In the words of the company, for who may read them; the report names it for everybody else. */
function SeverityName({ code }: { code: string }) {
  const { t } = useApprovalsTranslation();
  const severities = useSeverities(useContext(SharedSeverities));
  return <>{severities.state.status === 'failed' ? t('fact.noName') : severities.name(code)}</>;
}

function Value({ row, request }: { row: FactRow; request: ApprovalRequest }) {
  const { t } = useApprovalsTranslation();
  const text = useFactText();
  const permissions = usePermissions();
  if (row.value.kind === 'severity') return READS_SEVERITIES.some((right) => permissions.can(right)) ? <SeverityName code={row.value.code} /> : <>{t('fact.noName')}</>;
  if (row.value.kind !== 'violation') return <>{text(row.value)}</>;
  if (request.request_type_code === 'violation_report') return request.entity_ref ? <ViolationName id={request.entity_ref} reported /> : <>{t('fact.noName')}</>;
  return request.entity_ref && permissions.can(PERMISSION.disciplineRead) ? <ViolationName id={request.entity_ref} /> : <>{t('fact.noName')}</>;
}

/** The record behind the request, for those who may open it (the payroll run has its own card). */
function useRecordLink(request: ApprovalRequest): { href: string; label: string } | null {
  const { t } = useApprovalsTranslation();
  const { can } = usePermissions();
  const id = request.entity_ref;
  const facts = (request.facts ?? {}) as Record<string, unknown>;
  switch (request.request_type_code) {
    case 'loan':
      return id && can(PERMISSION.loansRead) ? { href: LOANS_PATHS.loan(id), label: t('fact.open.LOAN') } : null;
    case 'loan_change':
      return typeof facts.loan_id === 'string' && can(PERMISSION.loansRead)
        ? { href: LOANS_PATHS.loan(facts.loan_id), label: t('fact.open.LOAN') }
        : null;
    case 'eos_settlement':
      return id && can(PERMISSION.eosRead) ? { href: EOS_PATHS.settlement(id), label: t('fact.open.EOS') } : null;
    case 'discipline_penalty':
      return id && can(PERMISSION.disciplineRead) ? { href: DISCIPLINE_PATHS.violation(id), label: t('fact.open.VIOLATION') } : null;
    case 'custody_request':
      return can(PERMISSION.custodyAssignmentManage) ? { href: CUSTODY_PATHS.requests, label: t('fact.open.CUSTODY') } : null;
    default:
      return null;
  }
}

/** What the approver needs from the record itself: the facts hold no free text, everyone who reads a request reads them. */
interface RecordDetails {
  /** A loan (T-0228): whether the employee's consent to the deduction is needed and there. */
  consent_check?: LoanConsentCheck | null;
  stage?: LoanStage;
  first_month?: string;
  /** The company's own name of its type (T-0279 S4); the facts of the request hold only the rule it follows. */
  loan_type?: { name_ar: string; name_en: string } | null;
  /** A custody request (T-0154): the company's own type, and when it is needed. */
  custody_type?: { name_ar: string; name_en: string } | null;
  wanted_on?: string;
  expected_return_on?: string | null;
  reason?: string | null;
  note?: string | null;
  purpose?: string | null;
  addressee?: string | null;
}

const RECORD_TEXTS = ['note', 'purpose', 'addressee', 'reason'] as const;
const RECORD_DATES = ['wanted_on', 'expected_return_on'] as const;

/**
 * Details of the loan or letter behind the request (T-0194), for who holds the right to read such records. The
 * server decides again for this one: refused or not found adds nothing and is no error (`details` stays null).
 */
function useRecordDetails(request: ApprovalRequest) {
  const client = useApiClient();
  const { can } = usePermissions();
  const type = request.request_type_code;
  const mayRead =
    (type === 'loan' && can(PERMISSION.loansRead)) ||
    (type === 'letter' && can(PERMISSION.lettersRead)) ||
    (type === 'custody_request' && can(PERMISSION.custodyAssignmentRead));
  const id = mayRead ? request.entity_ref : null;
  const { state, reload } = useApiLoad<RecordDetails | null>((): Promise<ClientResult<RecordDetails | null>> => {
    if (!id) return Promise.resolve({ data: null, response: new Response() });
    if (type === 'custody_request') return custodyApi.getRequest(client, id);
    return type === 'loan' ? loansApi.get(client, id) : lettersApi.get(client, id);
  }, [client, type, id]);
  const refused = state.status === 'failed' && (state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND');
  return {
    details: id && state.status === 'ready' ? state.data : null,
    loading: !!id && state.status === 'loading',
    failed: !!id && state.status === 'failed' && !refused,
    retry: reload,
  };
}

/**
 * The request's facts with their names and units. A fact without a name here is counted in a
 * sentence, never printed (T-0184): "28228851" next to `net_total` was read as 28 million.
 */
export function RequestFactsList({ request, withheld = false }: { request: ApprovalRequest; withheld?: boolean }) {
  const { t } = useApprovalsTranslation();
  const link = useRecordLink(request);
  const monthLabel = useMonthLabel();
  const { details, loading, failed, retry } = useRecordDetails(request);
  const { rows, texts, hidden } = readFacts(request.request_type_code, request.facts);
  const dates = useDateFormatters();
  const pick = usePick();
  const asked = [
    ...(details?.custody_type ? [{ key: 'custody_type' as const, text: pick(details.custody_type.name_ar, details.custody_type.name_en) }] : []),
    ...RECORD_DATES.flatMap((key) => (details?.[key] ? [{ key, text: dates.civil(details[key]) }] : [])),
  ];
  const month = rows.some((row) => row.key === 'first_month') ? null : details?.first_month;
  const written = RECORD_TEXTS.flatMap((key) => {
    const text = details?.[key]?.trim();
    return text ? [{ key, text }] : [];
  });
  if (rows.length + texts.length + written.length + asked.length + hidden === 0 && !month && !loading && !failed) {
    // Amounts left out of the answer are not "no details": the reader is told so (T-0206).
    return <p className="text-sm text-muted-foreground">{t(withheld ? 'detail.withheld' : 'detail.noFacts')}</p>;
  }
  return (
    <div className="flex flex-col gap-3">
      {rows.length + texts.length + written.length + asked.length > 0 || month ? (
        <dl className="grid grid-cols-1 gap-x-8 gap-y-3 sm:grid-cols-2">
          {rows.map((row) => (
            <div key={row.key} className="flex flex-col gap-0.5">
              <dt className="text-xs text-muted-foreground">{t(`fact.label.${row.label}`)}</dt>
              <dd className="text-sm">
                {row.key === 'kind' && details?.loan_type ? pick(details.loan_type.name_ar, details.loan_type.name_en) : <Value row={row} request={request} />}
              </dd>
            </div>
          ))}
          {month ? (
            <div className="flex flex-col gap-0.5">
              <dt className="text-xs text-muted-foreground">{t('fact.label.first_month')}</dt>
              <dd className="text-sm">{monthLabel(month)}</dd>
            </div>
          ) : null}
          {asked.map(({ key, text }) => (
            <div key={key} className="flex flex-col gap-0.5">
              <dt className="text-xs text-muted-foreground">{t(`fact.label.${key}`)}</dt>
              <dd className="text-sm">{text}</dd>
            </div>
          ))}
          {written.map(({ key, text }) => (
            <div key={key} className="flex flex-col gap-0.5">
              <dt className="text-xs text-muted-foreground">{t(`fact.record.${key}`)}</dt>
              <dd className="text-sm break-words whitespace-pre-line">{text}</dd>
            </div>
          ))}
          {texts.map((text, index) => (
            <div key={index} className="flex flex-col gap-0.5">
              <dt className="text-xs text-muted-foreground">{t('fact.label.extra')}</dt>
              <dd className="text-sm break-words">{text}</dd>
            </div>
          ))}
        </dl>
      ) : null}
      {details?.consent_check && details.stage ? <ConsentOfRequest request={request} check={details.consent_check} stage={details.stage} /> : null}
      {loading ? <p className="text-sm text-muted-foreground">{t('fact.loading')}</p> : null}
      {failed ? (
        <InlineMessage tone="warning" role="status">
          <p>{t('fact.record.failed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2" onClick={retry}>
            {t('resubmit.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {hidden > 0 ? <InlineMessage tone="info">{t('fact.more', { count: hidden })}</InlineMessage> : null}
      {withheld ? <p className="text-sm text-muted-foreground">{t('detail.withheld')}</p> : null}
      {link ? (
        <p className="text-sm">
          <Link href={link.href} className="inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline sm:min-h-0">
            {link.label}
          </Link>
        </p>
      ) : null}
    </div>
  );
}

/** What the approver must know about the employee's consent to a loan (T-0228); the employee reads it about himself. */
function ConsentOfRequest({ request, check, stage }: { request: ApprovalRequest; check: LoanConsentCheck; stage: LoanStage }) {
  const aboutMe = useIsAboutMe(request);
  const me = useMyMembershipId();
  const own = aboutMe || (!!me && request.requester_membership_id === me && !sentFor(request));
  const loan = request.entity_ref;
  return (
    <Suspense fallback={null}>
      <LoanConsentNote check={check} stage={stage} own={own} answerAt={loan ? LOANS_PATHS.consent(loan) : undefined} onPapers={loan ? () => navigate(LOANS_PATHS.loanPapers(loan)) : undefined} />
    </Suspense>
  );
}

/** To the signed papers of the loan behind a request, for who may open the loan. */
export function LoanPaperLink({ request }: { request: ApprovalRequest }) {
  const { t } = useApprovalsTranslation();
  const { can } = usePermissions();
  if (request.request_type_code !== 'loan' || !request.entity_ref || !can(PERMISSION.loansRead)) return null;
  return (
    <Link href={LOANS_PATHS.loanPapers(request.entity_ref)} className="font-medium underline underline-offset-4">
      {t('decide.toLoanPaper')}
    </Link>
  );
}

/** One line under the request's name: "December 2026 · Net 282,288.51 SAR" (inbox row, decision dialog). */
export function RequestFactsLine({ request, className }: { request: ApprovalRequest; className?: string }) {
  const { t } = useApprovalsTranslation();
  const text = useFactText();
  const { can } = usePermissions();
  const namesSeverity = READS_SEVERITIES.some((right) => can(right));
  const parts = readFacts(request.request_type_code, request.facts).rows.filter(
    (row) => row.line && (row.value.kind !== 'severity' || namesSeverity) && !(row.value.kind === 'money' && row.value.halalas === 0 && !row.lineLabel),
  );
  if (parts.length === 0) return null;
  return (
    <span className={className ?? 'block text-xs font-normal text-muted-foreground'}>
      {parts.map((row, index) => (
        <Fragment key={row.key}>
          {index > 0 ? ' · ' : null}
          {row.lineLabel ? `${t(`fact.label.${row.label}`)} ` : null}
          {row.value.kind === 'violation' ? null : row.value.kind === 'severity' ? <SeverityName code={row.value.code} /> : text(row.value)}
        </Fragment>
      ))}
    </span>
  );
}
