//! T-0041 cross-tenant isolation suite (claude-qa). Part 1: closed-world coverage of the database
//! and the SQL layer, run as the real runtime roles (`app_user`, `app_worker`) against real RLS.
//!
//! - [`registry`]: the suite's own lists (tenant tables + their insert fixture, the ADR-0002 A1.1
//!   global allow-list, the documented role memberships, the composite-FK probes). The coverage tests
//!   compare them with the catalog in both directions, so a new table / FK / definer function that
//!   nobody registered turns CI red with its name.
//! - [`fixture`]: tenants A, B (every string marked `zz-tenant-b-…`) and C (empty), every default role,
//!   a user who is a member of both A and B, at least one row of every registered table.
//! - [`catalog`]: the closed-world and hardening checks. Each returns a list of problems instead of
//!   panicking, so the canary tests can prove that each check goes red on a known-bad migration.
//! - [`probe`]: runtime-role transactions with a chosen `app.tenant_id` and error capture/masking.
//! - [`scan`]: the static source checks (I-SQL-6 session-level settings, I-SQL-10 SQL text).
//!
//! All data is synthetic (CONSTRAINTS rule 21).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)] // Test code: a failed step is a failed test.

pub mod catalog;
pub mod fixture;
pub mod probe;
pub mod registry;
pub mod scan;
