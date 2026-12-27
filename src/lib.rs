//! A small medical-volume engine: DICOM Part 10 parsing, series assembly,
//! CPU reslicing/MIP, and deterministic PNG output.
//!
//! Not a medical device; see the README for scope and limitations.

mod base64;
pub mod cli;
mod crc;
pub mod dicom;
pub mod doctor;
pub mod error;
mod gzip;
mod hash;
pub mod i18n;
mod identity;
mod limits;
pub mod mcp;
mod nifti;
mod privacy;
pub mod render;
#[cfg(test)]
mod testing;
pub mod viewer;
pub mod volume;
