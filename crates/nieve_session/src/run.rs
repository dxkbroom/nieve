//! Run a checked file's entry function with the minimal interpreter.

use std::panic::AssertUnwindSafe;

use nieve_analysis::db::{self, Host, RunError, RunLimits, RunValue};
use salsa::Cancelled;

use crate::{PackageData, Snapshot, SourceFile};

impl Snapshot {
    /// Run the function named `entry` declared in `file` when `file` is analyzed within
    /// `package`. Host functions go to `host`. Check the file first: the runner does not run bodies
    /// with error diagnostics.
    pub fn run(
        &self,
        package: PackageData,
        file: SourceFile,
        entry: &str,
        arguments: Vec<String>,
        host: &mut dyn Host,
        limits: RunLimits,
    ) -> Result<Result<RunValue, RunError>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            db::run_entry(&self.db, package, file, entry, arguments, host, limits)
        }))
    }
}
