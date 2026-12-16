import type { Schemas } from '@datropix/api-client';

// Generated contract types (T-0148 contract-first commit). Never hand-written shapes.
export type Task = Schemas['Task'];
export type TaskListItem = Schemas['TaskListItem'];
export type TaskPage = Schemas['TaskPage'];
export type TaskSummary = Schemas['TaskSummary'];
export type TaskState = Schemas['TaskState'];
export type TaskPriority = Schemas['TaskPriority'];
export type TaskSource = Schemas['TaskSource'];
export type TaskRecordType = Schemas['TaskRecordType'];
export type TaskRecordLink = Schemas['TaskRecordLink'];
export type TaskRecordSummary = Schemas['TaskRecordSummary'];
export type TaskRecordFact = Schemas['TaskRecordFact'];
export type TaskProofMode = Schemas['TaskProofMode'];
export type TaskClosure = Schemas['TaskClosure'];
export type TaskMember = Schemas['TaskMember'];
export type TaskRoleRef = Schemas['TaskRoleRef'];
export type TaskActions = Schemas['TaskActions'];
export type TaskChecklistItem = Schemas['TaskChecklistItem'];
export type TaskComment = Schemas['TaskComment'];
export type TaskCommentPage = Schemas['TaskCommentPage'];
export type TaskEvent = Schemas['TaskEvent'];
export type TaskEventKind = Schemas['TaskEventKind'];
export type TaskEventPage = Schemas['TaskEventPage'];
export type TaskDoneInput = Schemas['TaskDoneInput'];
export type NewTaskInput = Schemas['NewTaskInput'];
export type TaskUpdateInput = Schemas['TaskUpdateInput'];
export type TaskRepeatInput = Schemas['TaskRepeatInput'];
export type TaskRepeatFrequency = Schemas['TaskRepeatFrequency'];
export type TaskRepeatEnd = Schemas['TaskRepeatEnd'];
export type TaskBulkInput = Schemas['TaskBulkInput'];
export type TaskBulkAction = Schemas['TaskBulkAction'];
export type TaskBulkResult = Schemas['TaskBulkResult'];
export type TaskSeries = Schemas['TaskSeries'];
export type TaskTemplate = Schemas['TaskTemplate'];
export type TaskTemplateList = Schemas['TaskTemplateList'];
export type EmployeeRef = Schemas['EmployeeRef'];

export const TASK_STATES: readonly TaskState[] = ['OPEN', 'IN_PROGRESS', 'WAITING', 'DONE', 'CANCELLED'];
export const OPEN_TASK_STATES: readonly TaskState[] = ['OPEN', 'IN_PROGRESS', 'WAITING'];
export const TASK_PRIORITIES: readonly TaskPriority[] = ['LOW', 'NORMAL', 'HIGH', 'URGENT'];
export const TASK_SOURCES: readonly TaskSource[] = [
  'MANUAL',
  'REQUEST',
  'LEAVE',
  'LOAN',
  'CUSTODY',
  'LETTER',
  'VIOLATION',
  'PAYROLL',
  'ONBOARDING',
  'OFFBOARDING',
  'DOCUMENT',
];
export const TASK_RECORD_TYPES: readonly TaskRecordType[] = [
  'REQUEST',
  'LEAVE_REQUEST',
  'LOAN',
  'CUSTODY_ASSIGNMENT',
  'LETTER',
  'VIOLATION',
  'PAYROLL_RUN',
  'EOS_SETTLEMENT',
  'IDENTITY_DOCUMENT',
  'EMPLOYEE',
];
export const PROOF_MODES: readonly TaskProofMode[] = ['RECORD', 'CHECKLIST', 'SELF'];
export const REPEAT_FREQUENCIES: readonly TaskRepeatFrequency[] = ['DAILY', 'WEEKLY', 'MONTHLY', 'YEARLY', 'EVERY_N_DAYS'];
export const REPEAT_ENDS: readonly TaskRepeatEnd[] = ['NEVER', 'AFTER_COUNT', 'ON_DATE'];

/** The list tabs of `/tasks` (spec 11 §1) — the contract's `view`. */
/** RECEIVED = done tasks whose result is sent to the caller (T-0199). */
export type TaskView = 'MINE' | 'GIVEN' | 'RECEIVED' | 'ALL';
export const TASK_VIEWS: readonly TaskView[] = ['MINE', 'GIVEN', 'RECEIVED', 'ALL'];
