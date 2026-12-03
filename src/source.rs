use std::path::Path;

use nieve_session::{Session, Snapshot, SourceFile};

/// Read one file into a fresh session and return a snapshot to query it.
pub(crate) fn load_file(path: &Path) -> Result<(Snapshot, SourceFile), String> {
    let mut session = Session::new();
    let file = session.load_file(path).map_err(|error| error.to_string())?;
    Ok((session.snapshot(), file))
}
