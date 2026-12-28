import type { ApiClient } from '@datropix/api-client';
import type {
  LetterInput,
  LetterKindInput,
  LetterKindPatch,
  LetterLanguage,
  LetterPreviewInput,
  LetterStatus,
  LetterTemplateInput,
  LetterType,
  TemplateText,
} from './lettersTypes';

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
  /** Every kind: the five built-in ones first, then the company's own. Kinds are never deleted. */
  kinds: (client: ApiClient) => client.GET('/v1/letters/kinds'),
  createKind: (client: ApiClient, body: LetterKindInput) => client.POST('/v1/letters/kinds', { body }),
  updateKind: (client: ApiClient, code: string, body: LetterKindPatch) =>
    client.PATCH('/v1/letters/kinds/{code}', { params: { path: { code } }, body }),
  /** A new version of a COMPANY kind's wording; a built-in letter is saved with `updateTemplate`. */
  saveWording: (client: ApiClient, code: string, language: LetterLanguage, body: TemplateText) =>
    client.PUT('/v1/letters/kinds/{code}/templates/{language}', { params: { path: { code, language } }, body }),
  /** Newest first: the first one is the current wording. */
  versions: (client: ApiClient, code: string, language: LetterLanguage) =>
    client.GET('/v1/letters/kinds/{code}/templates/{language}/versions', { params: { path: { code, language } } }),
  /** The field catalog. The request questions of a kind are added by the screen, which knows unsaved ones too. */
  placeholders: (client: ApiClient) => client.GET('/v1/letters/placeholders'),
  /** A PDF for an invented employee; nothing is stored. */
  preview: (client: ApiClient, body: LetterPreviewInput) => client.POST('/v1/letters/preview', { body, parseAs: 'blob' }),
  /** Public: no session needed. */
  verify: (client: ApiClient, code: string) => client.GET('/v1/letters/verify/{code}', { params: { path: { code } } }),
};
