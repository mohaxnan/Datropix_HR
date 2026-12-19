import type { Schemas } from '@datropix/api-client';

/** Custody shapes — the T-0124 contract (`contracts/openapi.yaml`, generated client). Money = integer halalas. */
export type Asset = Schemas['Asset'];
export type AssetInput = Schemas['AssetInput'];
export type AssetUpdate = Schemas['AssetUpdate'];
export type AssetPage = Schemas['AssetPage'];
export type AssetCategory = Schemas['AssetCategory'];
export type AssetStatus = Schemas['AssetStatus'];
export type Assignment = Schemas['Assignment'];
export type AssignmentInput = Schemas['AssignmentInput'];
export type AssignmentPage = Schemas['AssignmentPage'];
export type AssignmentStatus = Schemas['AssignmentStatus'];
export type Condition = Schemas['Condition'];
export type ReturnInput = Schemas['ReturnInput'];
export type Clearance = Schemas['Clearance'];

export const ASSET_CATEGORIES: readonly AssetCategory[] = [
  'LAPTOP',
  'PHONE',
  'VEHICLE',
  'ACCESS_CARD',
  'SIM_CARD',
  'KEY',
  'TOOL',
  'UNIFORM',
  'OTHER',
];

/** Conditions an asset can be handed over in (LOST only exists on return). */
export const HANDOVER_CONDITIONS: readonly Condition[] = ['NEW', 'GOOD', 'FAIR', 'POOR', 'DAMAGED'];
export const RETURN_CONDITIONS: readonly Condition[] = ['NEW', 'GOOD', 'FAIR', 'POOR', 'DAMAGED', 'LOST'];

// The lifecycle of T-0154 (B2).
export type AssetState = Schemas['AssetState'];
export type CustodyType = Schemas['CustodyType'];
export type CustodyTypeRef = Schemas['AssetTypeRef'];
export type CustodyStage = Schemas['CustodyStage'];
export type CustodyUndertaking = Schemas['CustodyUndertaking'];
export type CustodyRequest = Schemas['CustodyRequest'];
export type CustodyRequestInput = Schemas['CustodyRequestInput'];
export type CustodyRequestKind = Schemas['CustodyRequestKind'];
export type CustodyRequestStatus = Schemas['CustodyRequestStatus'];
export type CustodySummary = Schemas['CustodySummary'];
export type DisputeReason = Schemas['CustodyDisputeReason'];
export type DisputeInput = Schemas['CustodyDisputeInput'];
export type TransferInput = Schemas['CustodyTransferInput'];
export type CustodyTypeInput = Schemas['CustodyTypeInput'];
export type CustodyTypeUpdate = Schemas['CustodyTypeUpdate'];
export type UndertakingInput = Schemas['CustodyUndertakingInput'];
export type NumberKind = Schemas['AssetNumberKind'];
export type CorrectionInput = Schemas['CustodyCorrectionInput'];

export const NUMBER_KINDS: readonly NumberKind[] = ['SERIAL', 'PLATE', 'IMEI', 'CARD_NUMBER', 'NONE'];
export const DISPUTE_REASONS: readonly DisputeReason[] = ['NOT_RECEIVED', 'CONDITION_DIFFERS', 'MISSING_ACCESSORIES', 'OTHER'];
/** A damaged or lost item is returned, never passed on. */
export const TRANSFER_CONDITIONS: readonly Condition[] = ['NEW', 'GOOD', 'FAIR', 'POOR'];

// Damaged, lost or incomplete items (T-0154 B3).
export type DamageCase = Schemas['CustodyDamageCase'];
export type DamageStatus = Schemas['CustodyDamageStatus'];
export type DamageInput = Schemas['CustodyDamageInput'];
export type DamageUpdate = Schemas['CustodyDamageUpdate'];
export type DamageDecisionInput = Schemas['CustodyDamageDecisionInput'];
export type ObjectionInput = Schemas['CustodyObjectionInput'];
export type ObjectionAnswerInput = Schemas['CustodyObjectionAnswerInput'];
export type ObjectionOutcome = Schemas['CustodyObjectionOutcome'];
export type PaymentInput = Schemas['CustodyPaymentInput'];
export type WaiveInput = Schemas['CustodyWaiveInput'];
export type ToldInput = Schemas['CustodyToldInput'];
export type ToldVia = Schemas['CustodyToldVia'];
