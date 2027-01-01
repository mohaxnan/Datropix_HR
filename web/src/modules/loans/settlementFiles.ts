import type { ApiClient } from '@datropix/api-client';
import { type Problem, checkFile, problemOf } from '@/components/attachments/fileRules';
import { createFilesApi, sha256Hex } from '@/components/attachments/filesApi';

/** The code loans registered for the files of an early payment. */
export const SETTLEMENT_FILE_OWNER_TYPE = 'loan_settlement';

/** Puts one file to a payment that was just recorded; null = it is there. The payment stays recorded either way. */
export async function attachToSettlement(client: ApiClient, paymentId: string, file: File): Promise<Problem | null> {
  const checked = await checkFile(file);
  if (!checked.ok) return checked.problem;
  const sha256 = await sha256Hex(file).catch(() => null);
  if (!sha256) return 'INSECURE';
  const files = createFilesApi(client, SETTLEMENT_FILE_OWNER_TYPE);
  const added = await files.register({ owner_type: SETTLEMENT_FILE_OWNER_TYPE, owner_id: paymentId, file_name: file.name.trim(), content_type: checked.contentType, size_bytes: file.size, sha256 });
  if (!added.ok) return problemOf(added.failure);
  const sent = await files.upload(added.data.id, file, { signal: new AbortController().signal, onProgress: () => undefined });
  return sent.ok ? null : problemOf(sent.failure);
}
