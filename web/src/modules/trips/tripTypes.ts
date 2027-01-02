import type { Schemas } from '@datropix/api-client';

/** Business trips (T-0270), from the contract. */
export type Trip = Schemas['PayrollTrip'];
export type TripPage = Schemas['PayrollTripPage'];
export type TripForm = Schemas['PayrollTripForm'];
export type TripInput = Schemas['PayrollTripInput'];
export type TripStatus = Schemas['PayrollTripStatus'];
export type TripProblem = Schemas['PayrollTripProblem'];
export type TripAllowance = Schemas['PayrollTripAllowance'];
export type TripAllowances = Schemas['PayrollTripAllowances'];
export type TripTerms = Schemas['PayrollTripTerms'];

/** The built-in request type of a trip. */
export const TRIP_TYPE_CODE = 'business_trip';
