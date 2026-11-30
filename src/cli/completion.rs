#[derive(usage_rs::Args)]
pub(super) struct Completion {
    /// Shell to generate completions for
    #[usage(choices("bash", "fish", "nu", "powershell", "zsh"))]
    shell: String,
}

impl Completion {
    pub(super) fn run(self) {
        let shell = usage_rs::complete::Shell::from_name(&self.shell)
            .expect("the CLI validates the shell name");
        print!("{}", usage_rs::script::script("nieve", shell));
    }
}
