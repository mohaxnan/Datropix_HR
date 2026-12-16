// `fetch` cannot report how much of an upload has left the device; XMLHttpRequest can. This is the network layer
// handed to the generated client for that ONE call: address, headers (CSRF) and session handling stay the client's.

/** A little more than the server waits for the bytes (120 s), so a dead connection ends with "retry". */
const UPLOAD_TIMEOUT_MS = 150_000;

/** `onProgress` gets 0–100. Rejects like `fetch` does: no answer = TypeError, cancelled = AbortError. */
export function progressFetch(file: Blob, onProgress: (percent: number) => void) {
  return (request: Request): Promise<Response> =>
    new Promise((resolve, reject) => {
      const xhr = new XMLHttpRequest();
      const abort = () => xhr.abort();
      const settle = (finish: () => void) => {
        request.signal.removeEventListener('abort', abort);
        finish();
      };
      const lost = () => settle(() => reject(new TypeError('upload: no answer')));
      xhr.open(request.method, request.url);
      request.headers.forEach((value, name) => xhr.setRequestHeader(name, value));
      xhr.timeout = UPLOAD_TIMEOUT_MS;
      xhr.upload.onprogress = (event) => {
        if (event.lengthComputable && event.total > 0) onProgress(Math.floor((event.loaded / event.total) * 100));
      };
      xhr.onload = () =>
        settle(() => {
          const type = xhr.getResponseHeader('content-type');
          const requestId = xhr.getResponseHeader('x-request-id');
          const headers = new Headers();
          if (type) headers.set('content-type', type);
          if (requestId) headers.set('x-request-id', requestId);
          resolve(new Response(xhr.status === 204 ? null : xhr.responseText, { status: xhr.status, headers }));
        });
      xhr.onerror = lost;
      xhr.ontimeout = lost;
      xhr.onabort = () => settle(() => reject(new DOMException('upload cancelled', 'AbortError')));
      if (request.signal.aborted) {
        reject(new DOMException('upload cancelled', 'AbortError'));
        return;
      }
      request.signal.addEventListener('abort', abort);
      xhr.send(file);
    });
}
