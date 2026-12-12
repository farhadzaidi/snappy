//! Asking before `snappy uninstall` changes anything. It asks in the terminal itself, so a
//! question still reaches the person when the input was redirected, as `curl … | bash` does.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};

use super::messages::CLOSE_WINDOW;

/// The terminal, to read the answer from.
#[cfg(windows)]
const TERMINAL: &str = "CONIN$";
#[cfg(not(windows))]
const TERMINAL: &str = "/dev/tty";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    /// There's no terminal to ask in.
    NoTerminal,
}

/// Asks `question`, which no answer but yes agrees to.
pub fn ask(question: &str) -> Answer {
    let Ok(terminal) = File::open(TERMINAL) else {
        return Answer::NoTerminal;
    };
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    match BufReader::new(terminal).read_line(&mut answer) {
        Ok(0) | Err(_) => {
            println!();
            Answer::NoTerminal
        }
        Ok(_) => read(&answer),
    }
}

/// Keeps a console window opened for `snappy uninstall` on screen until the person presses
/// Enter, so what it said doesn't vanish with it.
pub fn wait_to_close() {
    let Ok(terminal) = File::open(TERMINAL) else {
        return;
    };
    print!("{CLOSE_WINDOW}");
    let _ = std::io::stdout().flush();
    let _ = BufReader::new(terminal).read_line(&mut String::new());
}

fn read(answer: &str) -> Answer {
    if answer.trim_start().starts_with(['y', 'Y']) {
        Answer::Yes
    } else {
        Answer::No
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_yes_agrees() {
        assert_eq!(read("y\n"), Answer::Yes);
        assert_eq!(read("  Yes\n"), Answer::Yes);
        assert_eq!(read("\n"), Answer::No);
        assert_eq!(read("no\n"), Answer::No);
        assert_eq!(read("sure\n"), Answer::No);
    }
}
