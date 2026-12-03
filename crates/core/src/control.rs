//! Rules that block, and the safety around them (ADR-030).
//!
//! Everything here is pure. The server decides when to look at the rules, the store keeps them
//! and `spiderred-winnet` makes Windows block a program. These modules only answer questions:
//! may this rule be made, does it apply now, which program files does it cover, how is the
//! change put in words.

pub mod changes;
pub mod desired;
pub mod guard;
pub mod known_paths;
pub mod limits;
pub mod protection;
pub mod rules;
pub mod timing;
