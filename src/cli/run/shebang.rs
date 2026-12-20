//! Accept a `#!` first line without changing the grammar: rewrite it as a `//` comment.

use std::{io, path::Path};

use nieve_session::Vfs;

/// Reads source files, turning a leading `#!` into `//` so the rest of the line is a comment.
/// Preserve byte offsets and avoid turning `#!/…` into a documentation comment.
pub(crate) struct ShebangVfs {
    inner: Box<dyn Vfs>,
}

impl ShebangVfs {
    pub(crate) fn std() -> Self {
        Self {
            inner: Box::new(nieve_session::StdVfs),
        }
    }
}

impl Vfs for ShebangVfs {
    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        let mut text = self.inner.read_to_string(path)?;
        // Real shebangs are `#!…`; `#![…]` is an inner annotation and must stay intact.
        if text.starts_with("#!") && !text.starts_with("#![") {
            if text.starts_with("#!/") {
                text.replace_range(..3, "// ");
            } else {
                text.replace_range(..2, "//");
            }
        }
        Ok(text)
    }
}
