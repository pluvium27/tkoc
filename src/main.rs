//! tkoc v0.2.
//!
//! This crate builds the single `tkoc.wasm` shared by the browser and the CLI.
//! The WASI `main` below is the CLI entry point; `abi` exports the functions
//! used by the browser Worker. Both live in the same wasm module.

mod abi;
mod analyze;
mod cli;
mod lang;
mod lang_data;
mod tokenizer;

fn main() {
    // The CLI is the WASI command entry point; the ABI exports live alongside it.
    std::process::exit(cli::run());
}
