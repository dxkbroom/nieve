mod cli;
mod report;
mod source;

fn main() -> std::process::ExitCode {
    cli::Cli::parse().run()
}
