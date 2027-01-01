//! Pay formulas as data (ADR-0018 with amendment 1; T-0251 S5, T-0280 S3a). Pure: no database, no clock, no text that is
//! run.
//!
//! - [`parts`]: what a formula is made of. An ordered list, as it is stored and sent.
//! - [`Formula::read`]: the list becomes a tree, or a list of named problems ([`Problem`]) with the place of each.
//! - [`Formula::work_out`]: the tree with the values of one person, in exact fractions ([`exact`]). Nothing is rounded but
//!   where the formula says so; the caller rounds once, at the end of the line ([`work_out_line`]).
//! - [`sentence`]: the rule in words, Arabic and English.
//! - [`order_of`]: in which order formulas that use each other are worked out, or the circle they form.
//!
//! **Size.** [`Limits::BASE`] for what a person types into a frame, [`Limits::WHOLE`] for a whole stored formula. They bound
//! the time and the depth of everything here: the parser only goes deeper at a bracket.

pub mod exact;
mod order;
pub mod parts;
mod problem;
mod read;
mod sentence;
#[cfg(test)]
mod tests;
mod work;

pub use exact::Exact;
pub use order::order_of;
pub use parts::{Function, Operator, Part, TextValue, Variable};
pub use problem::{LineProblem, Problem, ProblemCode};
pub use read::{Formula, Limits, Vocabulary, in_frame};
pub use sentence::{ItemName, Sentence, sentence};
pub use work::{Value, Values, work_out_line};
