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
