use super::FileArgs;

/// Show function and initializer overloads with full declarations and inferred throws
#[derive(usage_rs::Args)]
#[usage(
    example(
        "nieve lsp declaration examples/semantics/valid/overloads.nv choose",
        help = "Show every overload of choose"
    ),
    example(
        "nieve lsp declaration examples/packages/upload_client/src/resume.nv UploadChunk",
        help = "Show initializer overloads for an imported struct"
    ),
    example(
        "nieve lsp declaration examples/packages/upload_client/src/resume.nv",
        help = "Show all functions and explicit initializers declared in a file"
    ),
    output(
        "json",
        default,
        media_type = "application/json",
        framing = "json",
        help = "Overload families with signatures, full declarations, and source locations"
    )
)]
pub(super) struct Declaration {
    #[usage(flatten)]
    file: FileArgs,
    /// Function or struct name in scope. Omit to list declarations from the file.
    name: Option<String>,
}

impl Declaration {
    pub(super) fn run(self) -> Result<(), String> {
        self.file
            .run(nieve_lsp::Query::Declaration { name: self.name })
    }
}
