import { CircleAlertIcon, FingerprintIcon, MapPinIcon, MapPinOffIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { TIME_PATHS } from '@/modules/time/paths';
import { saudiTimeOf } from '@/modules/time/timeModel';
import { linkClasses, MeCard } from '../meUi';
import { useMeTranslation } from '../useMeTranslation';
import { punchApi } from './punchApi';
import {
  type GeoFailure,
  GEO_OPTIONS,
  type PunchDirection,
  type PunchFailure,
  type PunchResult,
  type PunchStatus,
  type SelfPunch,
  type SelfPunchInput,
  cardView,
  distanceWords,
  geoFailureOf,
  hidesCard,
  offersCorrection,
  offersRetry,
  otherDirection,
  punchFailureOf,
  stopsPunching,
  toPositionInput,
} from './punchModel';
import { PunchNoticeDialog } from './PunchNoticeDialog';
import { PunchReminders } from './PunchReminders';

/** How long the button rests after a 429 (6 tries a minute, card S2). */
const RATE_PAUSE_MS = 60_000;

/** Reads the position ONCE, only when called (after the tap and after «اطلعت»): no watch, no cache (W2-2). */
function readPosition(): Promise<{ ok: true; position: GeolocationPosition } | { ok: false; failure: GeoFailure }> {
  const geo = typeof navigator === 'undefined' ? undefined : navigator.geolocation;
  if (!geo || typeof geo.getCurrentPosition !== 'function') return Promise.resolve({ ok: false, failure: 'UNSUPPORTED' });
  return new Promise((resolve) => {
    geo.getCurrentPosition(
      (position) => resolve({ ok: true, position }),
      (error) => resolve({ ok: false, failure: geoFailureOf(error.code) }),
      GEO_OPTIONS,
    );
  });
}

function newKey(): string {
  return crypto.randomUUID();
}

type Phase = 'idle' | 'locating' | 'sending';
type NoticeState = { mode: 'acknowledge'; direction: PunchDirection; updated: boolean } | { mode: 'read' } | null;

/**
 * «تسجيل الحضور» — the employee checks in or out from the browser (T-0242 W2, spec ux/18 §2). First on «صفحتي».
 * No card when the company has self-punch off, without the right, or with no employee behind the account.
 * One tap = one fresh Idempotency-Key; the position is read only after the tap (and after «اطلعت» when the
 * notice is due) and goes into the POST body and nowhere else — not storage, a URL or a log (security W2-1 /
 * W2-2). Only a tap whose answer was lost keeps its body in memory (`lostTap`) for the same-key resend; any real
 * answer or a new tap drops it. Coordinates are never shown: places by name only (O1).
 */
export function PunchCard() {
  const { t } = useMeTranslation();
  const client = useApiClient();
  const status = useApiLoad(() => punchApi.status(client), [client]);
  const [phase, setPhase] = useState<Phase>('idle');
  const [result, setResult] = useState<PunchResult | null>(null);
  const [notice, setNotice] = useState<NoticeState>(null);
  const [ackBusy, setAckBusy] = useState(false);
  const [ackProblem, setAckProblem] = useState<'versionChanged' | 'ackError' | null>(null);
  const [stopped, setStopped] = useState(false);
  const [pausedUntil, setPausedUntil] = useState<number | null>(null);
  /** The last tap whose answer was lost (network / 5xx): «حاول مرة ثانية» resends it as is, same key. Memory only. */
  const lostTap = useRef<{ key: string; body: SelfPunchInput } | null>(null);
  /** The direction of the last tap, so «حاول مرة ثانية» after a browser failure repeats that one. */
  const lastDirection = useRef<PunchDirection | null>(null);
  /** The newest status, for answers that arrive after a re-render (an await later). */
  const latest = useRef<PunchStatus | null>(null);

  useEffect(() => {
    if (pausedUntil === null) return;
    const timer = window.setTimeout(() => setPausedUntil(null), Math.max(0, pausedUntil - Date.now()));
    return () => window.clearTimeout(timer);
  }, [pausedUntil]);

  if (status.state.status === 'loading') {
    return (
      <MeCard id="punch" title={t('punch.title')} icon={FingerprintIcon}>
        <div aria-hidden="true" className="h-12 animate-pulse rounded-input bg-muted" />
      </MeCard>
    );
  }
  if (status.state.status === 'failed') {
    if (hidesCard(status.state.failure)) return null;
    return (
      <MeCard id="punch" title={t('punch.title')} icon={FingerprintIcon}>
        <InlineMessage tone="danger" role="alert">
          {t('punch.loadError')}
        </InlineMessage>
        <div>
          <Button type="button" variant="outline" onClick={status.reload}>
            {t('punch.retry')}
          </Button>
        </div>
      </MeCard>
    );
  }

  const data = status.state.data;
  latest.current = data;
  const view = cardView(data);
  if (view === 'hidden') return null;
  const busy = phase !== 'idle' || pausedUntil !== null;

  /** Re-reads the status without the loading skeleton (after a punch, a new notice version…). */
  async function refresh(): Promise<PunchStatus | null> {
    const outcome = await callApi(() => punchApi.status(client));
    if (!outcome.ok) return null;
    latest.current = outcome.data;
    status.setData(outcome.data);
    return outcome.data;
  }

  async function send(key: string, body: SelfPunchInput) {
    setPhase('sending');
    let failure: PunchFailure | null = null;
    let created: SelfPunch | null = null;
    try {
      const answer = await punchApi.punch(client, key, body);
      if (answer.response.status === 201 && answer.data) created = answer.data.punch;
      else failure = punchFailureOf(answer.response.status, answer.error);
    } catch {
      failure = { kind: 'network' };
    }
    setPhase('idle');
    if (created) {
      lostTap.current = null;
      setResult({ kind: 'done', punch: created });
      const punch = created;
      const now = latest.current ?? data;
      status.setData({ ...now, next_direction: otherDirection(punch.direction), today: [...now.today.filter((p) => p.id !== punch.id), punch] });
      void refresh();
      return;
    }
    if (!failure) return;
    // Only a lost answer keeps the tap for a resend with the same key; any real answer ends it.
    lostTap.current = failure.kind === 'network' ? { key, body } : null;
    setResult({ kind: 'failed', failure });
    if (failure.kind === 'rateLimited') setPausedUntil(Date.now() + RATE_PAUSE_MS);
    if (failure.kind === 'refused' && stopsPunching(failure.code)) setStopped(true);
    if (failure.kind === 'refused' && failure.code === 'PRIVACY_NOTICE_REQUIRED') {
      const fresh = await refresh();
      if (fresh) {
        // The notice itself is the way out: no stale refusal box or old warning behind it.
        setResult(null);
        setAckProblem(null);
        setNotice({ mode: 'acknowledge', direction: body.direction, updated: true });
      }
    }
  }

  /** Steps 2–3 of a tap: read the position once, then send it with a fresh key. */
  async function locateAndSend(direction: PunchDirection) {
    setPhase('locating');
    const read = await readPosition();
    if (!read.ok) {
      // Nothing is sent when the browser gives no position (card W2 acceptance).
      setPhase('idle');
      setResult({ kind: 'geo', failure: read.failure });
      return;
    }
    const body: SelfPunchInput = { direction, channel: 'WEB', position: toPositionInput(read.position) };
    await send(newKey(), body);
  }

  function tap(direction: PunchDirection) {
    // aria-disabled (not disabled) while busy keeps the focus on the button (spec D4, WCAG 2.4.3).
    if (busy) return;
    setResult(null);
    lostTap.current = null;
    lastDirection.current = direction;
    if (!data.notice.acknowledged) {
      setAckProblem(null);
      setNotice({ mode: 'acknowledge', direction, updated: false });
      return;
    }
    void locateAndSend(direction);
  }

  function retry() {
    const lost = lostTap.current;
    setResult(null);
    if (lost) void send(lost.key, lost.body);
    else void locateAndSend(lastDirection.current ?? data.next_direction);
  }

  async function acknowledge(direction: PunchDirection) {
    setAckBusy(true);
    setAckProblem(null);
    const outcome = await callApi(() => punchApi.acknowledge(client, { version: data.notice.version, channel: 'WEB' }));
    setAckBusy(false);
    if (outcome.ok) {
      const next = { ...(latest.current ?? data), notice: outcome.data };
      latest.current = next;
      status.setData(next);
      setNotice(null);
      // The same tap goes on: he does not tap twice (D7).
      void locateAndSend(direction);
      return;
    }
    if (outcome.failure.code === 'CONFLICT' || outcome.failure.details.some((d) => d.code === 'NOTICE_VERSION_CHANGED')) {
      setAckProblem('versionChanged');
      await refresh();
      return;
    }
    setAckProblem('ackError');
  }

  const direction = data.next_direction;
  const policyMode = t(`punch.modeShort.${data.policy.mode}`);
  const policyLine = data.policy.name
    ? t('punch.policyLine', { policy: data.policy.name, mode: policyMode })
    : t('punch.policyLineNoName', { mode: policyMode });

  return (
    <MeCard id="punch" title={t('punch.title')} icon={FingerprintIcon} className="md:col-span-2 xl:col-span-3">
      <p className="text-sm text-muted-foreground">{policyLine}</p>
      {view === 'blocked' ? <p className="text-sm">{t('punch.blocked')}</p> : null}
      {view === 'webNotAllowed' ? <p className="text-sm">{t('punch.webNotAllowed')}</p> : null}
      {view === 'allowed' && !stopped ? (
        <div className="flex flex-col items-stretch gap-2 sm:items-start">
          <Button
            type="button"
            size="lg"
            className="h-12 w-full text-base sm:w-auto sm:min-w-64"
            aria-disabled={busy || undefined}
            aria-busy={phase !== 'idle' || undefined}
            onClick={() => tap(direction)}
          >
            <FingerprintIcon aria-hidden="true" />
            {phase === 'locating' ? t('punch.locating') : phase === 'sending' ? t('punch.sending') : t(direction === 'IN' ? 'punch.in' : 'punch.out')}
          </Button>
          <Button type="button" variant="link" className="h-auto px-0 py-1 whitespace-normal text-start" aria-disabled={busy || undefined} onClick={() => tap(otherDirection(direction))}>
            {t(direction === 'IN' ? 'punch.otherOut' : 'punch.otherIn')}
          </Button>
          <p className="text-xs text-muted-foreground">{t('punch.permissionHint')}</p>
          <PlacesLine status={data} />
          <button type="button" className={`${linkClasses} self-start`} onClick={() => setNotice({ mode: 'read' })}>
            {t('punch.howWeUse')}
          </button>
        </div>
      ) : null}
      <div role="status" aria-live="polite">
        {result?.kind === 'done' ? <DoneMessage punch={result.punch} /> : null}
        {result?.kind === 'later' ? <p className="text-sm text-muted-foreground">{t('punch.notice.laterLine')}</p> : null}
      </div>
      <div role="alert">
        {result?.kind === 'geo' ? (
          <FailureBox text={t(`punch.geo.${result.failure}`)} onRetry={result.failure === 'UNSUPPORTED' ? null : retry} />
        ) : null}
        {result?.kind === 'failed' ? <RefusalBox failure={result.failure} onRetry={retry} paused={pausedUntil !== null} /> : null}
      </div>
      <TodayList punches={data.today} />
      {/* Who may not check in himself gets no reminders (T-0265); one who may only by phone does. */}
      {view === 'blocked' ? null : <PunchReminders />}
      {notice?.mode === 'acknowledge' ? (
        <PunchNoticeDialog
          notice={data.notice}
          mode="acknowledge"
          updated={notice.updated}
          busy={ackBusy}
          problem={ackProblem}
          onAcknowledge={() => void acknowledge(notice.direction)}
          onClose={() => {
            // «ليس الآن»: no punch, no geolocation call.
            setNotice(null);
            setAckProblem(null);
            setResult({ kind: 'later' });
          }}
        />
      ) : null}
      {notice?.mode === 'read' ? <PunchNoticeDialog notice={data.notice} mode="read" onClose={() => setNotice(null)} /> : null}
    </MeCard>
  );
}

function useDistance() {
  const { t } = useMeTranslation();
  return (metres: number) => {
    const words = distanceWords(metres);
    return t(words.key, words.count === undefined ? { n: words.n } : { n: words.n, count: words.count });
  };
}

/** The places he may punch at, by NAME only (never coordinates; more than three fold under <details>). */
function PlacesLine({ status }: { status: PunchStatus }) {
  const { t } = useMeTranslation();
  const pick = usePick();
  const names = status.allowed_locations.map((place) => pick(place.name_ar, place.name_en));
  if (names.length === 0) return null;
  if (names.length <= 3) return <p className="text-xs text-muted-foreground">{t('punch.places', { list: names.join(pick('، ', ', ')) })}</p>;
  return (
    <details className="text-xs text-muted-foreground">
      <summary className="cursor-pointer">{t('punch.placesCount', { n: names.length })}</summary>
      <ul className="mt-1 list-inside list-disc">
        {names.map((name, index) => (
          <li key={status.allowed_locations[index]!.id}>{name}</li>
        ))}
      </ul>
    </details>
  );
}

function DoneMessage({ punch }: { punch: SelfPunch }) {
  const { t } = useMeTranslation();
  return (
    <InlineMessage tone={punch.verdict === 'OUTSIDE' ? 'warning' : 'success'} className="flex flex-col gap-1">
      <p>{t(`punch.done.${punch.direction}`, { time: saudiTimeOf(punch.punched_at) })}</p>
      {punch.verdict === 'OUTSIDE' ? <p>{t('punch.outsideNote')}</p> : null}
    </InlineMessage>
  );
}

function FailureBox({ text, onRetry, correction = false, paused = false }: { text: string; onRetry: (() => void) | null; correction?: boolean; paused?: boolean }) {
  const { t } = useMeTranslation();
  return (
    <InlineMessage tone="danger" className="flex flex-col gap-2">
      <p>{text}</p>
      {onRetry || correction ? (
        <div className="flex flex-wrap items-center gap-3">
          {onRetry ? (
            <Button type="button" size="sm" variant="outline" disabled={paused} onClick={onRetry}>
              {t('punch.retry')}
            </Button>
          ) : null}
          {correction ? (
            <Link href={TIME_PATHS.attendance} className={linkClasses}>
              {t('punch.correction')}
            </Link>
          ) : null}
        </div>
      ) : null}
    </InlineMessage>
  );
}

function RefusalBox({ failure, onRetry, paused }: { failure: PunchFailure; onRetry: () => void; paused: boolean }) {
  const { t } = useMeTranslation();
  const pick = usePick();
  const distance = useDistance();
  if (failure.kind === 'rateLimited') return <FailureBox text={t('punch.refused.rateLimited')} onRetry={onRetry} paused={paused} />;
  if (failure.kind === 'network') return <FailureBox text={t('punch.refused.network')} onRetry={onRetry} />;
  if (failure.kind === 'unknown') return <FailureBox text={t('punch.refused.unknown')} onRetry={onRetry} />;
  const { code, nearest } = failure;
  const text =
    code === 'OUTSIDE_FENCE' && nearest
      ? t('punch.refused.OUTSIDE_FENCE_NEAR', { place: pick(nearest.name_ar, nearest.name_en), distance: distance(nearest.distance_m) })
      : t(`punch.refused.${code}`);
  return <FailureBox text={text} onRetry={offersRetry(code) ? onRetry : null} correction={offersCorrection(code)} />;
}

/** Today's punches, oldest first: time · direction · verdict · source, flags as extra chips (spec ux/18 §2.4). */
function TodayList({ punches }: { punches: readonly SelfPunch[] }) {
  const { t } = useMeTranslation();
  const pick = usePick();
  const distance = useDistance();
  const sorted = [...punches].sort((a, b) => a.punched_at.localeCompare(b.punched_at));
  return (
    <div className="flex flex-col gap-2 border-t border-border pt-3">
      <h3 className="text-sm font-medium">{t('punch.today')}</h3>
      {sorted.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('punch.todayNone')}</p>
      ) : (
        <ul aria-label={t('punch.today')} className="flex flex-col gap-2">
          {sorted.map((punch) => (
            <li key={punch.id} className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
              <bdi className="tabular-nums">{saudiTimeOf(punch.punched_at)}</bdi>
              <span aria-hidden="true">·</span>
              <span>{t(`punch.direction.${punch.direction}`)}</span>
              {/* A1: HR entry and imports carry no fence check, so no verdict chip for them. */}
              {punch.verdict === 'INSIDE' ? (
                <Badge tone="success" icon={MapPinIcon}>
                  {t('punch.verdict.INSIDE', { place: punch.location ? pick(punch.location.name_ar, punch.location.name_en) : '—' })}
                </Badge>
              ) : null}
              {punch.verdict === 'OUTSIDE' ? (
                <Badge tone="warning" icon={MapPinOffIcon}>
                  {t('punch.verdict.OUTSIDE')}
                  {punch.distance_m !== null ? <bdi> · {distance(punch.distance_m)}</bdi> : null}
                </Badge>
              ) : null}
              {punch.flags
                .filter((flag) => flag !== 'OUTSIDE_FENCE')
                .map((flag) => (
                  <Badge key={flag} tone="warning" icon={CircleAlertIcon}>
                    {t(`punch.flag.${flag}`)}
                  </Badge>
                ))}
              <span className="text-xs text-muted-foreground">{t(`punch.source.${punch.source}`)}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
