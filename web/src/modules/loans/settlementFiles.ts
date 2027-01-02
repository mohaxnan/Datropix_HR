import type { ApiClient } from '@datropix/api-client';
import { type Problem, checkFile, problemOf } from '@/components/attachments/fileRules';
import { createFilesApi, sha256Hex } from '@/components/attachments/filesApi';
import { type CallOutcome, NETWORK_FAILURE, isUnsure } from '@/lib/apiResult';

/** The code loans registered for the files of an early payment. */
export const SETTLEMENT_FILE_OWNER_TYPE = 'loan_settlement';

/** What went wrong with the file; `MAYBE`: no answer came, and the payment does not show it. `LOST`: the dialog that had it was closed.
 * `HELD_BACK` (`OTHER` is a problem of an upload): it was chosen for a changed payment, and the one that is recorded is an earlier try. */
export type FileResult = Problem | 'MAYBE' | 'LOST' | 'HELD_BACK';

/** An upload that stands still this long is given up. */
const STILL_MS = 30_000;
/** Where the browser does not say how far an upload is: as long as 10 MB take on a slow line. */
const SILENT_MS = 120_000;

/**
 * Puts one file to a payment that was just recorded; null = it is there. The payment stays recorded either way, and an
 * upload never holds the dialog for ever. After a lost answer the files of the payment are read.
 */
export async function attachToSettlement(client: ApiClient, paymentId: string, file: File): Promise<FileResult | null> {
  const checked = await checkFile(file);
  if (!checked.ok) return checked.problem;
  const sha256 = await sha256Hex(file).catch(() => null);
  if (!sha256) return 'INSECURE';
  const files = createFilesApi(client, SETTLEMENT_FILE_OWNER_TYPE);
  const added = await inTime(files.register({ owner_type: SETTLEMENT_FILE_OWNER_TYPE, owner_id: paymentId, file_name: file.name.trim(), content_type: checked.contentType, size_bytes: file.size, sha256 }));
  // Without this answer the file itself was never sent.
  if (!added.ok) return problemOf(added.failure);
  const stop = new AbortController();
  let timer = setTimeout(() => stop.abort(), SILENT_MS);
  const sent = await files.upload(added.data.id, file, {
    signal: stop.signal,
    onProgress: () => {
      clearTimeout(timer);
      timer = setTimeout(() => stop.abort(), STILL_MS);
    },
  });
  clearTimeout(timer);
  if (sent.ok) return null;
  if (!isUnsure(sent.failure)) return problemOf(sent.failure);
  const now = await inTime(files.list(paymentId));
  return now.ok && now.data.some(({ id, uploaded_at }) => id === added.data.id && uploaded_at !== null) ? null : 'MAYBE';
}

/** A small call that gets no answer in time has none. */
async function inTime<T>(call: Promise<CallOutcome<T>>): Promise<CallOutcome<T>> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<CallOutcome<T>>((resolve) => {
    timer = setTimeout(() => resolve({ ok: false, failure: NETWORK_FAILURE }), STILL_MS);
  });
  const first = await Promise.race([call, late]);
  clearTimeout(timer);
  return first;
}
