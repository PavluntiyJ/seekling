//! `sf`, which searches file names from the command line.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(all(target_os = "linux", test))]
mod linux_tests;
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

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    linux::run(&args, &mut std::io::stdout(), &mut std::io::stderr()).into()
}

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {
    eprintln!("sf runs on Windows and Linux");
    std::process::exit(1);
}
