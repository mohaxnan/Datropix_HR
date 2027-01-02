import type { SettlementDifferenceInput } from './differences/differencesModel';
import type { SalaryMonthInput } from './salary/salaryModel';
import type { ApiClient } from '@datropix/api-client';
import type { Act } from './attendance/attendanceModel';
import type { SheetsQuery } from './attendance/sheetsModel';
import type { ListQuery } from './list/settlementFilters';
import type { GroupLeavePayInput, SettlementFormulaInput, SettlementFormulaPreviewInput, SettlementSettingsInput } from './settings/settingsModel';
import type { EarlierMonthAnswerInput, EntryKind, RecalculateInput, SettlementAmountInput, SettlementCustodyInput, SettlementEntryInput, SettlementEntryUpdate, SettlementExitLinesInput, SettlementInput, SettlementPaymentInput, SettlementPaymentReversalInput, SettlementRemarkInput, SettlementRemarkUpdate, SettlementRequestInput } from './eosTypes';

const one = (id: string) => ({ path: { settlement_id: id } });

export const EOS_PAGE_SIZE = 50;

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

/** Every end-of-service call (PROTOCOL §4: the generated client only). */
export const eosApi = {
  list: (client: ApiClient, query: ListQuery = {}) =>
    client.GET('/v1/eos/settlements', { params: { query: compact({ limit: EOS_PAGE_SIZE, ...query }) } }),
  /** The same settlements in the same order as an Excel file; more than 5000: 400 TOO_MANY_ROWS. */
  download: (client: ApiClient, query: ListQuery) => client.GET('/v1/eos/settlements/xlsx', { params: { query: compact(query) }, parseAs: 'blob' }),
  /** Calculates and saves a DRAFT (the calculator's "Calculate"). 409 OPEN_SETTLEMENT: one open per employee. */
  create: (client: ApiClient, body: SettlementInput) => client.POST('/v1/eos/settlements', { body }),
  get: (client: ApiClient, id: string) => client.GET('/v1/eos/settlements/{settlement_id}', { params: one(id) }),
  /** Recalculates a DRAFT with today's data, optionally with new terms. */
  recalculate: (client: ApiClient, id: string, body: RecalculateInput = {}) =>
    client.POST('/v1/eos/settlements/{settlement_id}/recalculate', { params: one(id), body }),
  /**
   * How HR resolves the un-returned custody of a DRAFT (T-0125): a charge per item (deducted from the
   * settlement) and one waiver reason for the rest. Replaces the previous resolution; recalculates.
   */
  resolveCustody: (client: ApiClient, id: string, body: SettlementCustodyInput) =>
    client.PUT('/v1/eos/settlements/{settlement_id}/custody', { params: one(id), body }),
  /**
   * What HR says about the exit lines of a DRAFT (T-0152 S2): deduct the worker's notice debt, both amounts are due,
   * the compensation the contract fixes. Replaces what was said before; recalculates.
   */
  resolveExitLines: (client: ApiClient, id: string, body: SettlementExitLinesInput) =>
    client.PUT('/v1/eos/settlements/{settlement_id}/exit-lines', { params: one(id), body }),
  /**
   * DRAFT → PENDING_APPROVAL (recalculated in the same step; a person confirms it in the approvals
   * inbox). 409 `custody: CUSTODY_OUTSTANDING` while an item is neither charged nor waived.
   */
  submit: (client: ApiClient, id: string) => client.POST('/v1/eos/settlements/{settlement_id}/submit', { params: one(id) }),
  /** The attendance sheets of settlements, the one asked for last first. */
  sheets: (client: ApiClient, query: SheetsQuery) => client.GET('/v1/eos/settlement-sheets', { params: { query: compact({ limit: EOS_PAGE_SIZE, ...query }) } }),
  /** The last days to review before it is sent. Also for who decides them and may not read the settlement. */
  attendance: (client: ApiClient, id: string) => client.GET('/v1/eos/settlements/{settlement_id}/attendance-sheet', { params: one(id) }),
  /** One step of that review; `daysKey` names the days that were shown. Every step answers how it stands now. */
  reviewAttendance: (client: ApiClient, id: string, act: Act, daysKey: string) => {
    const params = one(id);
    switch (act.kind) {
      case 'ask':
        return client.POST('/v1/eos/settlements/{settlement_id}/attendance-sheet', { params });
      case 'confirm':
        return client.POST('/v1/eos/settlements/{settlement_id}/attendance-sheet/confirm', { params, body: { days_key: daysKey } });
      case 'dismiss':
        return client.POST('/v1/eos/settlements/{settlement_id}/attendance-sheet/dismiss', { params, body: { days_key: daysKey, reason: act.reason, leave_overtime_unpaid: act.leaveOvertime } });
      case 'handOver':
        return client.POST('/v1/eos/settlements/{settlement_id}/attendance-sheet/hand-over', { params, body: { employee_id: act.to } });
    }
  },
  /** DRAFT → CANCELLED. */
  cancel: (client: ApiClient, id: string) => client.POST('/v1/eos/settlements/{settlement_id}/cancel', { params: one(id) }),
  /** Records that the net amount was paid outside the system. The same key with the same content is stored once. */
  recordPayment: (client: ApiClient, id: string, body: SettlementPaymentInput) =>
    client.POST('/v1/eos/settlements/{settlement_id}/payment', { params: one(id), body }),
  /** Takes back a payment record that was wrong; no money moves. */
  reversePayment: (client: ApiClient, id: string, body: SettlementPaymentReversalInput) =>
    client.POST('/v1/eos/settlements/{settlement_id}/payment/reversal', { params: one(id), body }),
  /** The names an addition or a deduction of this settlement may have; `q` finds one of the company's own names. */
  items: (client: ApiClient, id: string, kind: EntryKind, q?: string) =>
    client.GET('/v1/eos/settlements/{settlement_id}/items', { params: { ...one(id), query: compact({ kind, q }) } }),
  /** An addition or a deduction of a DRAFT. The same key with the same content is stored once. Every change recalculates. */
  addEntry: (client: ApiClient, id: string, body: SettlementEntryInput) => client.POST('/v1/eos/settlements/{settlement_id}/entries', { params: one(id), body }),
  /** An addition for each approved trip or ticket request named, all or none. One it has already changes nothing. */
  takeRequests: (client: ApiClient, id: string, requests: SettlementRequestInput[]) => client.POST('/v1/eos/settlements/{settlement_id}/requests', { params: one(id), body: { requests } }),
  changeEntry: (client: ApiClient, id: string, entryId: string, body: SettlementEntryUpdate) =>
    client.PUT('/v1/eos/settlements/{settlement_id}/entries/{entry_id}', { params: { path: { settlement_id: id, entry_id: entryId } }, body }),
  deleteEntry: (client: ApiClient, id: string, entryId: string, version: number) =>
    client.DELETE('/v1/eos/settlements/{settlement_id}/entries/{entry_id}', { params: { path: { settlement_id: id, entry_id: entryId }, query: { expected_version: version } } }),
  /** How one month from before is settled; `replaces` names the answer it takes the place of. The same again by the same person changes nothing. */
  answerMonth: (client: ApiClient, id: string, month: string, body: EarlierMonthAnswerInput) =>
    client.PUT('/v1/eos/settlements/{settlement_id}/earlier-months/{month}', { params: { path: { settlement_id: id, month } }, body }),
  /** Takes one changed attendance day into the draft or leaves it out. The same choice again changes nothing. */
  chooseDifference: (client: ApiClient, id: string, differenceId: string, body: SettlementDifferenceInput) =>
    client.PUT('/v1/eos/settlements/{settlement_id}/attendance-differences/{difference_id}', { params: { path: { settlement_id: id, difference_id: differenceId } }, body }),
  /** Pays a month of the last salary or leaves it out. The same decision again changes nothing. */
  decideSalaryMonth: (client: ApiClient, id: string, month: string, body: SalaryMonthInput) =>
    client.PUT('/v1/eos/settlements/{settlement_id}/salary-months/{month}', { params: { path: { settlement_id: id, month } }, body }),
  addRemark: (client: ApiClient, id: string, body: SettlementRemarkInput) => client.POST('/v1/eos/settlements/{settlement_id}/remarks', { params: one(id), body }),
  changeRemark: (client: ApiClient, id: string, remarkId: string, body: SettlementRemarkUpdate) =>
    client.PUT('/v1/eos/settlements/{settlement_id}/remarks/{remark_id}', { params: { path: { settlement_id: id, remark_id: remarkId } }, body }),
  deleteRemark: (client: ApiClient, id: string, remarkId: string, version: number) =>
    client.DELETE('/v1/eos/settlements/{settlement_id}/remarks/{remark_id}', { params: { path: { settlement_id: id, remark_id: remarkId }, query: { expected_version: version } } }),
  /** Another award or leave amount than the calculated one, or (null) back to it. The same again changes nothing. */
  setAmount: (client: ApiClient, id: string, body: SettlementAmountInput) => client.PUT('/v1/eos/settlements/{settlement_id}/amounts', { params: one(id), body }),
  /** Who set which amount and why, the calculated one first. */
  amountHistory: (client: ApiClient, id: string) => client.GET('/v1/eos/settlements/{settlement_id}/amounts', { params: one(id) }),
  /** What the company states about settlements, and what leave pay is counted on in each pay group. */
  settings: (client: ApiClient) => client.GET('/v1/eos/settlement-settings'),
  saveSettings: (client: ApiClient, body: SettlementSettingsInput) => client.PUT('/v1/eos/settlement-settings', { body }),
  saveLeavePay: (client: ApiClient, payGroupId: string, body: GroupLeavePayInput) =>
    client.PUT('/v1/eos/settlement-settings/groups/{pay_group_id}', { params: { path: { pay_group_id: payGroupId } }, body }),
  /** The formulas each pay group states, every version, with the company's rules written as one. */
  formulas: (client: ApiClient) => client.GET('/v1/eos/settlement-formulas'),
  /** What a formula says and gives with the numbers of an example; nothing is saved. */
  previewFormula: (client: ApiClient, body: SettlementFormulaPreviewInput) => client.POST('/v1/eos/settlement-formulas/preview', { body }),
  /** A new version of one formula of a pay group, or (null) the company's rules again. Answers the group as it is now. */
  saveFormula: (client: ApiClient, payGroupId: string, body: SettlementFormulaInput) =>
    client.POST('/v1/eos/settlement-formulas/groups/{pay_group_id}', { params: { path: { pay_group_id: payGroupId } }, body }),
  /** The data of the printable settlement (employee, employer, draft flag). */
  document: (client: ApiClient, id: string) =>
    client.GET('/v1/eos/settlements/{settlement_id}/document', { params: one(id) }),
};
