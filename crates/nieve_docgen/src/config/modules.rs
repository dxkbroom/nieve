use psychoscript_std::modules::{FsLoader, LoadedModule, ModuleLoader};

/// Leave parsing, module identity and evaluation to PsychoScript. Expose only
/// the authoring API and relative TypeScript modules within the copo.
pub(super) struct DocsLoader(pub FsLoader);

impl ModuleLoader for DocsLoader {
    fn load(&self, from: Option<&str>, spec: &str) -> Result<Option<LoadedModule>, String> {
        if spec == "nieve:docs" {
            return Ok(Some(LoadedModule::Source {
                id: spec.into(),
                code: include_str!("api.js").into(),
                typescript: false,
            }));
        }
        if !spec.starts_with("./") && !spec.starts_with("../") {
            return Err("only nieve:docs and relative TypeScript imports are available".into());
        }
        let path = if spec.ends_with(".ts") {
            spec.to_owned()
        } else {
            format!("{spec}.ts")
        };
        self.0.load(from, &path)
    }
}
