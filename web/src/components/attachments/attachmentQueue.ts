// The life of the files of ONE record on this screen, without React: choose → check → register → send → wait for
// the safety check → open or remove. One file is prepared and sent at a time (a phone holds one file in memory, and
// the server has few transfer places). Nothing here throws: every outcome is a state or a problem beside the file.
import type { ApiFailure } from '@/lib/apiResult';
import { MAX_FILES, type Problem, checkFile, problemOf } from './fileRules';
import { type FileRecord, type FilesApi, saveBlob, sha256Hex } from './filesApi';

export type AttachmentState =
  | 'preparing' // being checked on the device, hashed or registered
  | 'waiting' // for the record to be saved, or for its turn
  | 'uploading'
  | 'not_uploaded' // can be tried again
  | 'refused' // was never attached; another file is needed
  | 'incomplete' // registered earlier, its bytes never came, and this screen does not have the file
  | 'checking'
  | 'ready'
  | 'harmful'
  | 'check_failed';

export interface Attachment {
  readonly key: string;
  /** The server's id; null before it knows the file. */
  readonly fileId: string | null;
  readonly name: string;
  readonly size: number;
  readonly state: AttachmentState;
  /** 0–100 while uploading, when the browser reports it. */
  readonly percent: number | null;
  readonly problem: Problem | null;
  readonly busy: 'opening' | 'removing' | 'checking_again' | null;
  /** Downloaded in this session. */
  readonly opened: boolean;
}

/** `idle`: the record is not saved yet. `off`: no file storage (503); the record itself can still be saved. */
export type AttachmentsLoad = 'idle' | 'loading' | 'ready' | 'denied' | 'off' | 'failed';

export type AnnouncementKind =
  | 'started'
  | 'half'
  | 'received'
  | 'ready'
  | 'harmful'
  | 'check_failed'
  | 'checking_again'
  | 'check_paused'
  | 'cancelled'
  | 'removed'
  | 'opened'
  | 'problem';

export interface Announcement {
  readonly id: number;
  readonly kind: AnnouncementKind;
  readonly name: string;
  readonly problem: Problem | null;
}

export interface AttachmentsSnapshot {
  readonly load: AttachmentsLoad;
  readonly items: readonly Attachment[];
  /** The screen stopped asking for the result of the check; the person can ask again. */
  readonly checkPaused: boolean;
  /** The last few events, for screen readers. */
  readonly announcements: readonly Announcement[];
}

interface Item {
  readonly key: string;
  readonly name: string;
  readonly size: number;
  state: AttachmentState;
  percent: number | null;
  problem: Problem | null;
  busy: Attachment['busy'];
  opened: boolean;
  /** Passed the checks on the device (or came from the server), so it takes one of the places. */
  counted: boolean;
  file: File | null;
  contentType: string;
  sha256: string | null;
  serverId: string | null;
  /** An answer was lost: the server may hold this registration / these bytes already. */
  maybeRegistered: boolean;
  maybeSent: boolean;
  cancelled: boolean;
  abort: AbortController | null;
}

/** Seconds between two questions "is the check done?"; after the last one the screen stops asking. */
export const POLL_SECONDS: readonly number[] = [2, 3, 5, 8, 13, 20, 30, 30, 30];
const KEPT_ANNOUNCEMENTS = 5;

/** Nobody knows whether the server did it: no answer, or an answer from something in between. */
const isUnsure = (failure: ApiFailure) =>
  failure.code === 'NETWORK' || failure.code === 'INTERNAL' || failure.code === 'SERVICE_UNAVAILABLE';

const hasDetail = (failure: ApiFailure, ...codes: string[]) =>
  failure.details.some((detail) => codes.includes(detail.code));

/** Why a file was not removed, when trying again does not help. */
const KEPT_FOR_A_REASON: ReadonlySet<Problem> = new Set(['LEGAL_HOLD', 'RUN_CLOSED', 'RECORD_CLOSED', 'OWN_RECORD', 'CONFLICT'] satisfies Problem[]);

/** Trying the same file again can help. */
const RETRYABLE: ReadonlySet<Problem> = new Set([
  'NETWORK',
  'SERVICE_UNAVAILABLE',
  'DAMAGED',
  'SESSION',
  'CONFLICT',
  'OTHER',
] satisfies Problem[]);

const STATE_OF_STATUS: Readonly<Record<FileRecord['status'], AttachmentState>> = {
  AWAITING_UPLOAD: 'incomplete',
  QUARANTINED: 'checking',
  CLEAN: 'ready',
  INFECTED: 'harmful',
  SCAN_FAILED: 'check_failed',
  REMOVED: 'incomplete',
};

export class AttachmentQueue {
  private readonly api: FilesApi;
  private readonly ownerType: string;
  private readonly listeners = new Set<() => void>();
  private ownerId: string | null = null;
  private load: AttachmentsLoad = 'idle';
  private items: Item[] = [];
  private announcements: Announcement[] = [];
  private nextId = 1;
  private stopped = true;
  private running: Item | null = null;
  private loadTicket = 0;
  /** Raised by every change this screen made on the server: an older list must not undo it. */
  private changes = 0;
  private pollTimer: ReturnType<typeof setTimeout> | null = null;
  private pollStep = 0;
  private checkPaused = false;
  /** How many files fit here: the limit of a record, or fewer. */
  private max = MAX_FILES;
  private snapshot: AttachmentsSnapshot = { load: 'idle', items: [], checkPaused: false, announcements: [] };

  constructor(api: FilesApi, ownerType: string) {
    this.api = api;
    this.ownerType = ownerType;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  readonly getSnapshot = (): AttachmentsSnapshot => this.snapshot;

  setMax(max: number): void {
    this.max = max;
  }

  // --- life of the screen ------------------------------------------------------------------------

  /** The screen is there. Files chosen before the record had an id start now when `ownerId` is new. */
  start(ownerId: string | null): void {
    const another = this.ownerId !== null && this.ownerId !== ownerId;
    if (another) {
      for (const item of this.items) item.abort?.abort();
      this.items = [];
      this.announcements = [];
    }
    this.stopped = false;
    this.ownerId = ownerId;
    if (ownerId) void this.reload();
    else {
      this.load = 'idle';
      this.emit();
    }
  }

  /** The screen left: nothing is sent or asked any more. A registered file shows as incomplete next time. */
  stop(): void {
    this.stopped = true;
    this.loadTicket += 1;
    this.clearPoll();
    this.running?.abort?.abort();
  }

  async reload(): Promise<void> {
    const ownerId = this.ownerId;
    if (!ownerId || this.stopped) return;
    const ticket = ++this.loadTicket;
    this.load = 'loading';
    this.emit();
    const outcome = await this.api.list(ownerId);
    if (ticket !== this.loadTicket || this.stopped) return;
    if (!outcome.ok) {
      this.failLoad(outcome.failure);
      return;
    }
    this.load = 'ready';
    this.merge(outcome.data);
    this.resumePolling();
    this.emit();
    this.pump();
  }

  private failLoad(failure: ApiFailure): void {
    const denied = failure.kind === 'denied' || failure.code === 'NOT_FOUND';
    this.load = denied ? 'denied' : failure.code === 'SERVICE_UNAVAILABLE' ? 'off' : 'failed';
    const problem = denied ? 'FORBIDDEN' : problemOf(failure);
    for (const item of this.items) if (item.state === 'waiting') this.giveUp(item, problem);
    this.emit();
  }

  // --- what the person does ------------------------------------------------------------------------

  async add(files: readonly File[]): Promise<void> {
    const added = files.map((file) => this.newItem(file.name.trim(), file.size, 'preparing', file));
    this.items.push(...added);
    this.emit();
    for (const item of added) {
      const { file } = item;
      if (!file) continue;
      const check = await checkFile(file);
      if (this.isGone(item)) continue;
      if (!check.ok) {
        this.giveUp(item, check.problem);
      } else {
        item.contentType = check.contentType;
        await this.takePlace(item);
        if (this.isGone(item)) continue;
      }
      this.emit();
    }
    this.pump();
  }

  /** Continues an upload that was interrupted earlier, or takes a new place. */
  private async takePlace(item: Item): Promise<void> {
    const continues = (other: Item) => other.state === 'incomplete' && !other.busy && isSameFile(other, item);
    // Hashed here only when a name and a size fit; otherwise when it is the file's turn.
    if (item.file && this.items.some((other) => other.state === 'incomplete' && other.name === item.name && other.size === item.size)) {
      item.sha256 = await sha256Hex(item.file).catch(() => null);
      if (this.isGone(item)) return;
    }
    const open = this.items.find(continues);
    if (open) {
      item.serverId = open.serverId;
      this.items = this.items.filter((other) => other !== open);
    } else if (this.items.filter((other) => other.counted).length >= this.max) {
      this.giveUp(item, 'TOO_MANY_FILES');
      return;
    }
    item.counted = true;
    item.state = 'waiting';
    if (this.load === 'off') this.giveUp(item, 'SERVICE_UNAVAILABLE');
    else if (this.load === 'failed') this.giveUp(item, 'NETWORK');
    else if (this.load === 'denied') this.giveUp(item, 'FORBIDDEN');
  }

  /** Sends one file again, without registering it a second time. */
  retry(key: string): void {
    const item = this.find(key);
    if (!item?.file || item.state !== 'not_uploaded' || item.busy) return;
    item.problem = null;
    item.state = 'waiting';
    this.emit();
    if (this.load === 'ready') this.pump();
    else void this.reload();
  }

  /** "Try again" of the whole control: reads the list, then sends what is still waiting. */
  retryAll(): void {
    for (const item of this.items) {
      if (item.state === 'not_uploaded' && item.file && !item.busy) {
        item.problem = null;
        item.state = 'waiting';
      }
    }
    void this.reload();
  }

  /** Asks again for the result of the check. */
  checkNow(): void {
    this.checkPaused = false;
    this.pollStep = 0;
    this.emit();
    void this.poll();
  }

  /** Sends a file to the safety check again that could not be checked. It stays closed until it passed. */
  async checkAgain(key: string): Promise<void> {
    const item = this.find(key);
    if (!item?.serverId || item.state !== 'check_failed' || item.busy) return;
    item.busy = 'checking_again';
    item.problem = null;
    this.emit();
    const outcome = await this.api.checkAgain(item.serverId);
    this.changes += 1;
    item.busy = null;
    if (this.isGone(item) || this.stopped) return;
    if (outcome.ok) {
      const state = STATE_OF_STATUS[outcome.data.status];
      if (state === 'checking') {
        item.state = state;
        this.announce('checking_again', item);
        this.pollStep = 0;
        this.checkPaused = false;
        this.clearPoll();
        this.resumePolling();
      } else this.settle(item, state);
    } else if (hasDetail(outcome.failure, 'HARMFUL')) {
      this.settle(item, 'harmful');
    } else if (outcome.failure.code === 'NOT_FOUND') {
      // Somebody removed it meanwhile: the list says what is left.
      void this.reload();
    } else {
      item.problem = problemOf(outcome.failure);
      if (item.problem === 'NOT_UPLOADED') item.state = 'incomplete';
      this.announce('problem', item);
    }
    this.emit();
  }

  /** Removes a file, or cancels it while it is on its way. */
  async remove(key: string): Promise<void> {
    const item = this.find(key);
    if (!item || item.busy) return;
    const moving = item.state === 'uploading' || item.state === 'preparing' || item.state === 'waiting';
    const kind: AnnouncementKind = moving ? 'cancelled' : 'removed';
    item.cancelled = true;
    item.abort?.abort();
    if (!item.serverId) {
      this.drop(item);
      if (item.state !== 'refused') this.announce(kind, item);
      this.emit();
      // Only when nobody is registering it right now: that call cleans up after itself.
      if (item.maybeRegistered && item !== this.running) void this.discardLost(item);
      return;
    }
    item.busy = 'removing';
    item.problem = null;
    this.emit();
    const outcome = await this.api.remove(item.serverId);
    let gone = outcome.ok;
    if (!outcome.ok && outcome.failure.code === 'NOT_FOUND' && this.ownerId) {
      // 404 = no longer there, or not yours to remove. The list knows which.
      const list = await this.api.list(this.ownerId);
      gone = list.ok && !list.data.some((record) => record.id === item.serverId);
    }
    // Who may add but not remove gives up a file that never arrived: there is nothing to keep it for.
    if (!outcome.ok && outcome.failure.kind === 'denied' && item.file !== null) gone = true;
    this.changes += 1;
    item.busy = null;
    if (gone) {
      this.drop(item);
      this.announce(kind, item);
    } else {
      item.cancelled = false;
      const reason = outcome.ok ? 'OTHER' : problemOf(outcome.failure);
      item.problem = KEPT_FOR_A_REASON.has(reason) ? reason : 'NOT_REMOVED';
      if (moving) {
        item.state = 'not_uploaded';
        item.maybeSent = true;
      }
      this.announce('problem', item);
    }
    this.emit();
    this.pump();
  }

  async open(key: string): Promise<void> {
    const item = this.find(key);
    if (!item?.serverId || item.state !== 'ready' || item.busy) return;
    item.busy = 'opening';
    item.problem = null;
    item.opened = false;
    this.emit();
    const outcome = await this.api.open(item.serverId);
    item.busy = null;
    if (this.isGone(item) || this.stopped) return;
    if (outcome.ok) {
      saveBlob(outcome.data, item.name);
      item.opened = true;
      this.announce('opened', item);
    } else if (hasDetail(outcome.failure, 'HARMFUL')) {
      this.settle(item, 'harmful');
    } else if (hasDetail(outcome.failure, 'CHECK_FAILED')) {
      this.settle(item, 'check_failed');
    } else if (hasDetail(outcome.failure, 'BEING_CHECKED')) {
      this.settle(item, 'checking');
      this.resumePolling();
    } else {
      const reason = problemOf(outcome.failure);
      item.problem = reason === 'NETWORK' || reason === 'SERVICE_UNAVAILABLE' || reason === 'SESSION' ? reason : 'NOT_OPENED';
      this.announce('problem', item);
    }
    this.emit();
  }

  // --- sending -------------------------------------------------------------------------------------

  private pump(): void {
    if (this.running || this.stopped || this.load !== 'ready') return;
    const item = this.items.find((candidate) => candidate.state === 'waiting' && !candidate.busy);
    if (!item) return;
    this.running = item;
    void this.send(item).finally(() => {
      this.running = null;
      this.emit();
      this.pump();
    });
  }

  private async send(item: Item): Promise<void> {
    // A registration that turns out unusable (closed after a day, another person's) is replaced once.
    for (const mayReplace of [true, false]) {
      if (!(await this.register(item))) return;
      if ((await this.transfer(item, mayReplace)) === 'settled') return;
    }
  }

  /** Makes sure the server knows the file. `false` = stop here (a problem, or the person cancelled). */
  private async register(item: Item): Promise<boolean> {
    const { file } = item;
    const ownerId = this.ownerId;
    if (!file || !ownerId) return false;
    item.state = 'preparing';
    item.percent = null;
    this.emit();
    if (!item.sha256) {
      try {
        item.sha256 = await sha256Hex(file);
      } catch {
        return this.fail(item, 'UNREADABLE');
      }
      if (this.isGone(item)) return false;
      if (!item.sha256) return this.fail(item, 'INSECURE');
    }
    if (item.maybeRegistered && !item.serverId) {
      // The last answer was lost. The list says whether the registration arrived.
      const list = await this.api.list(ownerId);
      if (this.isGone(item)) return false;
      if (!list.ok) return this.fail(item, problemOf(list.failure));
      this.adopt(item, list.data);
      item.maybeRegistered = false;
    }
    if (item.serverId) return true;
    const outcome = await this.api.register({
      owner_type: this.ownerType,
      owner_id: ownerId,
      file_name: item.name,
      content_type: item.contentType,
      size_bytes: item.size,
      sha256: item.sha256,
    });
    this.changes += 1;
    if (outcome.ok) item.serverId = outcome.data.id;
    if (this.isGone(item)) {
      if (outcome.ok) void this.api.remove(outcome.data.id);
      else if (isUnsure(outcome.failure)) void this.discardLost(item);
      return false;
    }
    if (outcome.ok) return true;
    item.maybeRegistered = isUnsure(outcome.failure);
    if (outcome.failure.code === 'SERVICE_UNAVAILABLE') {
      this.failLoad(outcome.failure);
    }
    return this.fail(item, problemOf(outcome.failure));
  }

  /** Sends the bytes. `again` = this registration cannot be used; the caller registers a new one. */
  private async transfer(item: Item, mayReplace: boolean): Promise<'settled' | 'again'> {
    const { file, serverId } = item;
    if (!file || !serverId) return 'settled';
    if (this.stopped) {
      item.state = 'waiting';
      return 'settled';
    }
    if (item.maybeSent) {
      const seen = await this.api.get(serverId);
      if (this.isGone(item)) return 'settled';
      if (seen.ok && seen.data.status !== 'AWAITING_UPLOAD') {
        this.receive(item, seen.data);
        return 'settled';
      }
    }
    item.state = 'uploading';
    item.abort = new AbortController();
    this.announce('started', item);
    this.emit();
    const outcome = await this.api.upload(serverId, file, {
      signal: item.abort.signal,
      onProgress: (percent) => this.progress(item, percent),
    });
    item.abort = null;
    item.percent = null;
    this.changes += 1;
    if (this.isGone(item)) return 'settled';
    if (outcome.ok) {
      this.receive(item, outcome.data);
      return 'settled';
    }
    const { failure } = outcome;
    if (hasDetail(failure, 'ALREADY_UPLOADED')) {
      const seen = await this.api.get(serverId);
      if (this.isGone(item)) return 'settled';
      this.receive(item, seen.ok ? seen.data : null);
      return 'settled';
    }
    if (this.stopped) {
      item.maybeSent = true;
      item.state = 'waiting';
      return 'settled';
    }
    const damaged = hasDetail(failure, 'CHECKSUM_MISMATCH', 'SIZE_MISMATCH');
    if (mayReplace && (failure.code === 'NOT_FOUND' || damaged)) {
      if (damaged) await this.api.remove(serverId);
      item.serverId = null;
      item.maybeSent = false;
      return this.isGone(item) ? 'settled' : 'again';
    }
    const cut = failure.code === 'VALIDATION_FAILED' && failure.details.length === 0;
    const problem = cut ? 'NETWORK' : problemOf(failure);
    item.maybeSent = cut || isUnsure(failure);
    if (!RETRYABLE.has(problem)) {
      // This file will never be accepted: its registration must not keep one of the places.
      void this.api.remove(serverId);
      item.serverId = null;
    }
    this.fail(item, problem);
    return 'settled';
  }

  private progress(item: Item, percent: number): void {
    if (item.state !== 'uploading' || item.percent === percent) return;
    if (percent >= 50 && (item.percent ?? 0) < 50) this.announce('half', item);
    item.percent = percent;
    this.emit();
  }

  /** The bytes arrived (`null`: they did, but the details could not be read). */
  private receive(item: Item, record: FileRecord | null): void {
    item.file = null;
    item.problem = null;
    item.maybeSent = false;
    this.settle(item, record ? STATE_OF_STATUS[record.status] : 'checking');
    this.pollStep = 0;
    this.checkPaused = false;
    this.clearPoll();
    this.resumePolling();
    this.emit();
  }

  private settle(item: Item, state: AttachmentState): void {
    if (item.state === state) return;
    item.state = state;
    item.problem = null;
    if (state === 'checking') this.announce('received', item);
    else if (state === 'ready' || state === 'harmful' || state === 'check_failed') this.announce(state, item);
  }

  private fail(item: Item, problem: Problem): false {
    this.giveUp(item, problem);
    this.emit();
    return false;
  }

  private giveUp(item: Item, problem: Problem): void {
    item.problem = problem;
    item.percent = null;
    if (RETRYABLE.has(problem)) {
      item.state = 'not_uploaded';
    } else {
      item.state = 'refused';
      item.counted = false;
      item.file = null;
    }
    this.announce('problem', item);
  }

  // --- what the server says --------------------------------------------------------------------------

  /** Takes over the registration whose answer was lost: same file, still empty, not ours under another row. */
  private adopt(item: Item, records: readonly FileRecord[]): void {
    const taken = new Set(this.items.map((other) => other.serverId));
    const lost = records.find(
      (record) =>
        record.status === 'AWAITING_UPLOAD' &&
        !taken.has(record.id) &&
        record.file_name === item.name &&
        record.size_bytes === item.size &&
        item.sha256 !== null &&
        record.sha256 === item.sha256,
    );
    if (lost) item.serverId = lost.id;
  }

  private merge(records: readonly FileRecord[]): void {
    for (const item of this.items) if (item.maybeRegistered && !item.serverId) this.adopt(item, records);
    const known = new Map(this.items.filter((item) => item.serverId).map((item) => [item.serverId, item]));
    for (const record of records) {
      const item = known.get(record.id);
      if (item) {
        if (item !== this.running && !item.busy && !(item.file && record.status === 'AWAITING_UPLOAD')) {
          item.file = null;
          this.settle(item, STATE_OF_STATUS[record.status]);
        }
        continue;
      }
      // May be the one being registered at this moment; its own answer is on the way.
      if (record.status === 'AWAITING_UPLOAD' && this.running && !this.running.serverId) continue;
      const added = this.newItem(record.file_name, record.size_bytes, STATE_OF_STATUS[record.status], null);
      added.serverId = record.id;
      added.sha256 = record.sha256 ?? null;
      added.counted = true;
      this.items.push(added);
    }
    const ids = new Set(records.map((record) => record.id));
    this.items = this.items.filter(
      (item) => !item.serverId || item.file || item.busy || item === this.running || ids.has(item.serverId),
    );
  }

  private resumePolling(): void {
    if (this.pollTimer || this.checkPaused || this.stopped) return;
    if (!this.items.some((item) => item.state === 'checking')) return;
    const seconds = POLL_SECONDS[this.pollStep];
    if (seconds === undefined) {
      this.checkPaused = true;
      const item = this.items.find((candidate) => candidate.state === 'checking');
      if (item) this.announce('check_paused', item);
      return;
    }
    this.pollStep += 1;
    this.pollTimer = setTimeout(() => {
      this.pollTimer = null;
      void this.poll();
    }, seconds * 1000);
  }

  private async poll(): Promise<void> {
    if (!this.ownerId || this.stopped) return;
    const before = this.changes;
    const ticket = this.loadTicket;
    const outcome = await this.api.list(this.ownerId);
    if (this.stopped || ticket !== this.loadTicket) return;
    if (outcome.ok && before === this.changes) this.merge(outcome.data);
    if (!outcome.ok && outcome.failure.kind !== 'error') this.checkPaused = true;
    else this.resumePolling();
    this.emit();
  }

  private clearPoll(): void {
    if (this.pollTimer) clearTimeout(this.pollTimer);
    this.pollTimer = null;
  }

  /** Best effort: a registration whose answer was lost must not stay behind as an empty file. */
  private async discardLost(item: Item): Promise<void> {
    if (!this.ownerId) return;
    const list = await this.api.list(this.ownerId);
    if (!list.ok) return;
    this.adopt(item, list.data);
    if (item.serverId) await this.api.remove(item.serverId);
  }

  // --- bookkeeping -----------------------------------------------------------------------------------

  private newItem(name: string, size: number, state: AttachmentState, file: File | null): Item {
    return {
      key: `attachment-${this.nextId++}`,
      name,
      size,
      state,
      percent: null,
      problem: null,
      busy: null,
      opened: false,
      counted: false,
      file,
      contentType: '',
      sha256: null,
      serverId: null,
      maybeRegistered: false,
      maybeSent: false,
      cancelled: false,
      abort: null,
    };
  }

  private find(key: string): Item | undefined {
    return this.items.find((item) => item.key === key);
  }

  private isGone(item: Item): boolean {
    return item.cancelled || !this.items.includes(item);
  }

  private drop(item: Item): void {
    this.items = this.items.filter((other) => other !== item);
  }

  private announce(kind: AnnouncementKind, item: Item): void {
    const entry = { id: this.nextId++, kind, name: item.name, problem: kind === 'problem' ? item.problem : null };
    this.announcements = [...this.announcements, entry].slice(-KEPT_ANNOUNCEMENTS);
  }

  private emit(): void {
    this.snapshot = {
      load: this.load,
      items: this.items.map(({ key, serverId, name, size, state, percent, problem, busy, opened }) => ({
        key,
        fileId: serverId,
        name,
        size,
        state,
        percent,
        problem,
        busy,
        opened,
      })),
      checkPaused: this.checkPaused,
      announcements: this.announcements,
    };
    for (const listener of this.listeners) listener();
  }
}

/** The server names the hash only to the person who registered the file, so another person's is never taken over. */
const isSameFile = (a: Item, b: Item) => a.name === b.name && a.size === b.size && a.sha256 !== null && a.sha256 === b.sha256;
