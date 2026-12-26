//! Order suggestions. This library receives a player's observations only.
//! Its answers are ordinary untrusted orders, validated again by the simulation.
pub mod guidance;
pub mod harvest;
pub mod pilot;
pub mod relay;
pub mod selection;
