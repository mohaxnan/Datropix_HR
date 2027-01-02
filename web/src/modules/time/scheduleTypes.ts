import type { Schemas } from '@datropix/api-client';

/** Work patterns, roster, special cases and "my schedule" — the T-0144 contract (generated client). */
export type WorkPattern = Schemas['WorkPattern'];
export type WorkPatternInput = Schemas['WorkPatternInput'];
export type PatternKind = Schemas['PatternKind'];
export type PatternPeriod = Schemas['PatternPeriod'];
export type PatternPeriodInput = Schemas['PatternPeriodInput'];
export type PatternWarning = Schemas['PatternWarning'];
export type PatternWarningCode = Schemas['PatternWarningCode'];
export type LateCountsFrom = Schemas['LateCountsFrom'];
export type MissingOutRule = Schemas['MissingOutRule'];
export type OpenMode = Schemas['OpenMode'];
export type OvertimeMode = Schemas['OvertimeMode'];
export type ScheduleDay = Schemas['ScheduleDay'];
export type RosterRow = Schemas['RosterRow'];
export type Roster = Schemas['Roster'];
export type RosterDraft = Schemas['RosterDraft'];
export type RosterChangeInput = Schemas['RosterChangeInput'];
export type RosterAssignment = Schemas['RosterAssignment'];
export type RosterScopeInput = Schemas['RosterScopeInput'];
export type RosterPublishInput = Schemas['RosterPublishInput'];
export type RosterPublishPreview = Schemas['RosterPublishPreview'];
export type RosterPublishWarning = Schemas['RosterPublishWarning'];
export type RosterConflict = Schemas['RosterConflict'];
export type RosterConflictCode = Schemas['RosterConflictCode'];
export type RosterAffectedRequest = Schemas['RosterAffectedRequest'];
export type RosterDayCount = Schemas['RosterDayCount'];
export type RosterGroup = Schemas['RosterGroup'];
export type ShiftAssignmentKind = Schemas['ShiftAssignmentKind'];
export type CustomPeriodInput = Schemas['CustomPeriodInput'];
export type MySchedule = Schemas['MySchedule'];
export type EmployeeRule = Schemas['EmployeeRule'];
export type EmployeeRuleInput = Schemas['EmployeeRuleInput'];
export type EmployeeRuleDetails = Schemas['EmployeeRuleDetails'];
export type EmployeeRuleKind = Schemas['EmployeeRuleKind'];
/** A special case in the list, with where the employee works today. */
export type EmployeeRuleRow = Schemas['EmployeeRuleRow'];
export type EmployeeRuleBatchInput = Schemas['EmployeeRuleBatchInput'];
export type EmployeeRuleEndInput = Schemas['EmployeeRuleEndInput'];
export type EmployeeRuleBatchResult = Schemas['EmployeeRuleBatchResult'];
export type EmployeeRuleReason = Schemas['EmployeeRuleReason'];

export const EMPLOYEE_RULE_REASONS: readonly EmployeeRuleReason[] = ['SENIOR', 'FIELD', 'ARRANGEMENT', 'OTHER'];
export const PATTERN_COLORS: readonly number[] = [1, 2, 3, 4, 5, 6, 7, 8];

export type RosterImportResult = Schemas['RosterImportResult'];
export type RosterImportRow = Schemas['RosterImportRow'];
