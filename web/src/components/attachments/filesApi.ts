import type { ApiClient, Schemas } from '@datropix/api-client';
import { reportsUploadProgress } from '@/lib/api';
import { type CallOutcome, callApi } from '@/lib/apiResult';
import { progressFetch } from './uploadTransport';

export type FileRecord = Schemas['FileRecord'];
export type NewFileInput = Schemas['NewFileInput'];

/** The calls of `/v1/files/*` as the queue needs them. */
export interface FilesApi {
  list(ownerId: string): Promise<CallOutcome<FileRecord[]>>;
  get(fileId: string): Promise<CallOutcome<FileRecord>>;
  register(input: NewFileInput): Promise<CallOutcome<FileRecord>>;
  upload(
    fileId: string,
    file: File,
    options: { signal: AbortSignal; onProgress: (percent: number) => void },
  ): Promise<CallOutcome<FileRecord>>;
  remove(fileId: string): Promise<CallOutcome<true>>;
  /** Only a file whose check could not be done starts again; any other comes back as it is. */
  checkAgain(fileId: string): Promise<CallOutcome<FileRecord>>;
  /** Asks for a 60-second link of this person and fetches the file behind it at once. */
  open(fileId: string): Promise<CallOutcome<Blob>>;
}

export function createFilesApi(client: ApiClient, ownerType: string): FilesApi {
  const path = (fileId: string) => ({ path: { file_id: fileId } });
  return {
    async list(ownerId) {
      const outcome = await callApi(() =>
        client.GET('/v1/files', { params: { query: { owner_type: ownerType, owner_id: ownerId } } }),
      );
      return outcome.ok ? { ok: true, data: outcome.data.items } : outcome;
    },
    get: (fileId) => callApi(() => client.GET('/v1/files/{file_id}', { params: path(fileId) })),
    register: (input) => callApi(() => client.POST('/v1/files', { body: input })),
    upload: (fileId, file, { signal, onProgress }) =>
      callApi(() =>
        client.PUT('/v1/files/{file_id}/content', {
          params: path(fileId),
          headers: { 'Content-Type': 'application/octet-stream' },
          // The contract types binary content as `string`; the browser sends the file itself, straight from the disk.
          body: file as unknown as string,
          bodySerializer: (body: unknown) => body as BodyInit,
          signal,
          ...(reportsUploadProgress(client) ? { fetch: progressFetch(file, onProgress) } : {}),
        }),
      ),
    remove: (fileId) =>
      callApi(async () => {
        const { response, error } = await client.DELETE('/v1/files/{file_id}', { params: path(fileId) });
        return { response, error, data: response.ok ? (true as const) : undefined };
      }),
    checkAgain: (fileId) => callApi(() => client.POST('/v1/files/{file_id}/check', { params: path(fileId) })),
    async open(fileId) {
      const link = await callApi(() => client.POST('/v1/files/{file_id}/links', { params: path(fileId) }));
      if (!link.ok) return link;
      const token = link.data.url.split('/').pop() ?? '';
      // Fetched through the client, not by going to the address: a refusal becomes a message beside the file
      // and the page with the half-filled form never goes away.
      const content = await callApi(() =>
        client.GET('/v1/files/links/{token}', { params: { path: { token } }, parseAs: 'blob' }),
      );
      return content.ok ? { ok: true, data: content.data as unknown as Blob } : content;
    },
  };
}

/** SHA-256 with the browser's own Web Crypto; `null` where the page is not served over a secure connection. */
export async function sha256Hex(file: Blob): Promise<string | null> {
  if (!globalThis.crypto?.subtle) return null;
  const digest = await crypto.subtle.digest('SHA-256', await file.arrayBuffer());
  return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, '0')).join('');
}

/** Hands the file to the device (download). The address is released later: Safari reads it after the click. */
export function saveBlob(blob: Blob, fileName: string): void {
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = fileName;
  document.body.append(link);
  link.click();
  link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
}
