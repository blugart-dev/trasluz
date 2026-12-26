//! A small medical-volume engine: DICOM Part 10 parsing, series assembly,
//! CPU reslicing/MIP, and deterministic PNG output.
//!
//! Not a medical device; see the README for scope and limitations.

pub mod cli;
pub mod dicom;
pub mod doctor;
pub mod error;
mod limits;
pub mod mcp;
pub mod render;
pub mod volume;
