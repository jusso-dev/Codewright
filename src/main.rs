use clap::Parser;

fn main() {
    let args = codewright::cli::Cli::parse();
    if let Err(error) = codewright::cli::run(args) {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}
