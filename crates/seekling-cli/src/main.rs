//! `sf`, which searches file names from the command line.

#[cfg(windows)]
mod sf;
#[cfg(all(windows, test))]
mod tests;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    seekling_native::harden();
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    sf::run(&args, &mut std::io::stdout(), &mut std::io::stderr()).into()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("sf for Linux is in src/linux");
    std::process::exit(1);
}
