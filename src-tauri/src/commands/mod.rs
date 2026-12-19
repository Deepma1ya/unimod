//! Command surface for the UNIMOD shell. Each module owns one domain; every
//! command returns `Result<T, String>` so typed errors reach the frontend as
//! plain, displayable text.
pub mod attach;
pub mod catalog;
pub mod library;
pub mod settings;
