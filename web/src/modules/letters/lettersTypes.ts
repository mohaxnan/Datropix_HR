import type { Schemas } from '@datropix/api-client';

/** HR letter shapes — the T-0123 contract (`contracts/openapi.yaml` `/v1/letters/*`, generated client). */
export type Letter = Schemas['Letter'];
export type LetterInput = Schemas['LetterInput'];
export type LetterPage = Schemas['LetterPage'];
export type LetterStatus = Schemas['LetterStatus'];
export type LetterType = Schemas['LetterType'];
export type LetterLanguage = Schemas['Language'];
export type LetterTemplate = Schemas['LetterTemplate'];
export type LetterTemplateInput = Schemas['LetterTemplateInput'];
export type LetterTemplateList = Schemas['LetterTemplateList'];
export type Placeholder = Schemas['Placeholder'];
export type LetterVerification = Schemas['LetterVerification'];

/** Letter kinds, versions and the field catalog (T-0176 S1). */
export type LetterKind = Schemas['LetterKind'];
export type LetterKindList = Schemas['LetterKindList'];
export type LetterKindInput = Schemas['LetterKindInput'];
export type LetterKindPatch = Schemas['LetterKindPatch'];
export type AnswerField = Schemas['AnswerField'];
export type AnswerType = Schemas['AnswerType'];
export type DateStyle = Schemas['DateStyle'];
export type TemplateText = Schemas['TemplateText'];
export type LetterTemplateVersion = Schemas['LetterTemplateVersion'];
export type LetterPlaceholder = Schemas['LetterPlaceholder'];
export type LetterPlaceholderList = Schemas['LetterPlaceholderList'];
export type LetterPreviewInput = Schemas['LetterPreviewInput'];
export type PlaceholderClass = Schemas['PlaceholderClass'];

export const LETTER_TYPES: readonly LetterType[] = ['SALARY_CERTIFICATE', 'EXPERIENCE', 'NOC', 'EMBASSY', 'SALARY_TRANSFER'];
export const LETTER_LANGUAGES: readonly LetterLanguage[] = ['AR', 'EN'];
export const LETTER_STATUSES: readonly LetterStatus[] = ['PENDING', 'ISSUED', 'REJECTED', 'CANCELLED', 'REVOKED', 'ISSUE_FAILED'];
