import type { ApiClient } from '@datropix/api-client';
import type { LetterInput, LetterLanguage, LetterStatus, LetterTemplateInput, LetterType } from './lettersTypes';

export const LETTERS_PAGE_SIZE = 50;

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

const letter = (id: string) => ({ path: { letter_id: id } });

/** Every letters call (PROTOCOL §4: the generated client only — T-0123 contract). */
export const lettersApi = {
  list: (client: ApiClient, query: { employee_id?: string; status?: LetterStatus; cursor?: string } = {}) =>
    client.GET('/v1/letters', { params: { query: compact({ limit: LETTERS_PAGE_SIZE, ...query }) } }),
  /** PENDING at once; the approvals request is created with it. */
  request: (client: ApiClient, body: LetterInput) => client.POST('/v1/letters', { body }),
  get: (client: ApiClient, id: string) => client.GET('/v1/letters/{letter_id}', { params: letter(id) }),
  /** The PDF of an ISSUED letter as a Blob; 409 NOT_ISSUED / REVOKED otherwise. */
  pdf: (client: ApiClient, id: string) =>
    client.GET('/v1/letters/{letter_id}/pdf', { params: letter(id), parseAs: 'blob' }),
  revoke: (client: ApiClient, id: string) => client.POST('/v1/letters/{letter_id}/revoke', { params: letter(id) }),
  templates: (client: ApiClient) => client.GET('/v1/letters/templates'),
  updateTemplate: (client: ApiClient, type: LetterType, language: LetterLanguage, body: LetterTemplateInput) =>
    client.PUT('/v1/letters/templates/{letter_type}/{language}', { params: { path: { letter_type: type, language } }, body }),
  /** Public: no session needed. */
  verify: (client: ApiClient, code: string) => client.GET('/v1/letters/verify/{code}', { params: { path: { code } } }),
};
