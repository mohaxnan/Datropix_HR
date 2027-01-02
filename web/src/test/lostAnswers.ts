import { type RequestHandler, getResponse, http, HttpResponse } from 'msw';

/** The same server on a bad line: what `when` picks is carried out, and its answer never arrives. */
export function losingAnswers(handlers: RequestHandler[], when: (request: Request) => boolean): RequestHandler[] {
  const line = http.all('*', async ({ request }) => {
    if (!when(request)) return undefined;
    await getResponse(handlers, request.clone());
    return HttpResponse.error();
  });
  return [line, ...handlers];
}

/** A write to a path that ends like this. */
export const posts = (end: string) => (request: Request) => request.method === 'POST' && new URL(request.url).pathname.endsWith(end);
