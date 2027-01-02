import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createWebApiClient } from '@/lib/api';
import { until } from '@/test/until';
import { createFilesApi } from './filesApi';

/** A network that a test drives by hand. */
class FakeXhr {
  static last: FakeXhr;
  upload: { onprogress?: (event: { lengthComputable: boolean; loaded: number; total: number }) => void } = {};
  onload?: () => void;
  onerror?: () => void;
  onabort?: () => void;
  status = 0;
  responseText = '';
  sent: unknown;
  opened: string[] = [];
  headers = new Headers();
  constructor() {
    FakeXhr.last = this;
  }
  open(method: string, url: string) {
    this.opened = [method, new URL(url).pathname];
  }
  setRequestHeader(name: string, value: string) {
    this.headers.set(name, value);
  }
  getResponseHeader(name: string) {
    return name === 'content-type' ? 'application/json' : null;
  }
  send(body: unknown) {
    this.sent = body;
  }
  abort() {
    this.onabort?.();
  }
}

beforeEach(() => {
  vi.stubGlobal('XMLHttpRequest', FakeXhr);
});
afterEach(() => {
  vi.unstubAllGlobals();
});

async function upload() {
  const client = createWebApiClient('http://api.test');
  // The session middleware adds the CSRF header to every client call; the upload must carry it too.
  client.use({
    onRequest({ request }) {
      request.headers.set('X-CSRF-Token', 'synthetic');
      return request;
    },
  });
  const file = new File(['%PDF-'], 'a.pdf');
  const onProgress = vi.fn();
  const abort = new AbortController();
  const result = createFilesApi(client, 'synthetic_record').upload('f-1', file, { signal: abort.signal, onProgress });
  await until(() => expect(FakeXhr.last?.sent).toBe(file));
  return { xhr: FakeXhr.last, onProgress, abort, result };
}

describe('upload with progress through the generated client', () => {
  it('sends the file itself with the headers of the client, and reports progress', async () => {
    const { xhr, onProgress, result } = await upload();
    expect(xhr.opened).toEqual(['PUT', '/v1/files/f-1/content']);
    expect(xhr.headers.get('content-type')).toBe('application/octet-stream');
    expect(xhr.headers.get('x-csrf-token')).toBe('synthetic');
    xhr.upload.onprogress?.({ lengthComputable: true, loaded: 3, total: 8 });
    expect(onProgress.mock.calls).toEqual([[37]]);
    xhr.status = 200;
    xhr.responseText = JSON.stringify({ id: 'f-1', status: 'QUARANTINED' });
    xhr.onload?.();
    expect(await result).toEqual({ ok: true, data: { id: 'f-1', status: 'QUARANTINED' } });
  });

  it('a refusal keeps its reason code', async () => {
    const { xhr, result } = await upload();
    const details = [{ field: 'status', code: 'ALREADY_UPLOADED' }];
    xhr.status = 409;
    xhr.responseText = JSON.stringify({ error: { code: 'CONFLICT', message: 'x', request_id: null, details } });
    xhr.onload?.();
    expect(await result).toMatchObject({ ok: false, failure: { code: 'CONFLICT', details } });
  });

  it('no answer and a cancelled transfer end as a lost connection', async () => {
    const lost = await upload();
    lost.xhr.onerror?.();
    expect(await lost.result).toMatchObject({ ok: false, failure: { code: 'NETWORK' } });

    const cancelled = await upload();
    cancelled.abort.abort();
    expect(await cancelled.result).toMatchObject({ ok: false, failure: { code: 'NETWORK' } });
  });
});
