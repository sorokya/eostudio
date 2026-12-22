//! Locates the unpacked Endless Online server and client test data (DESIGN.md §9).

pub mod fixture;

use std::path::PathBuf;

/// Returns the test data root: `$EOSTUDIO_TESTDATA` if set and existing, otherwise
/// `<workspace>/target/testdata` if it exists.
pub fn path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("EOSTUDIO_TESTDATA") {
        let path = PathBuf::from(path);
        if path.exists() {
            return Some(path);
        }
    }
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = workspace.join("target/testdata");
    path.exists().then_some(path)
}

/// Returns the server test data directory (`server/` under [`path`]) if present.
pub fn server() -> Option<PathBuf> {
    subdir("server")
}

/// Returns the client test data directory (`client/` under [`path`]) if present.
pub fn client() -> Option<PathBuf> {
    subdir("client")
}

fn subdir(name: &str) -> Option<PathBuf> {
    let path = path()?.join(name);
    path.exists().then_some(path)
}
