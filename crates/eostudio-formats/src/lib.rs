//! Importers/exporters: vanilla, eoserv, deep; client data (EDF, EHF, ...); loss reports.
//! Built on `eolib`. wasm-clean.

mod text;

pub mod build;
pub mod client;
pub mod codec;
pub mod deep;
pub mod edf;
pub mod ehf;
pub mod emf;
pub mod eoserv;
pub mod loss;
pub mod migrate;
pub mod survey;
pub mod vanilla;
