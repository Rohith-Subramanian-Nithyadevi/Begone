//! `begone`: the command-line scanner. All of it lives in the library, which
//! the desktop app also runs when begone.exe isn't next to it.

fn main() -> anyhow::Result<()> {
    begone_cli::run_from(std::env::args_os())
}
