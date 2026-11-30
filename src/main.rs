mod cli;

fn main() -> std::process::ExitCode {
    cli::Cli::parse().run()
}
