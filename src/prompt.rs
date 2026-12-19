//! Questions for the person at the keyboard. A trait, so the tests can answer them.

use std::io::Write;

use ov_core::{OvError, OvErrorCode};
use zeroize::Zeroizing;

pub trait Prompt {
    /// Asks a question and shows what is typed.
    fn ask(&self, question: &str) -> Result<String, OvError>;
    /// Asks for a secret and shows nothing.
    fn secret(&self, question: &str) -> Result<Zeroizing<String>, OvError>;
    /// Says something.
    fn say(&self, line: &str);
}

/// The terminal. Questions and messages go to stderr, so stdout only ever has a command's result.
pub struct Terminal;

fn no_answer(e: std::io::Error) -> OvError {
    OvError::new(OvErrorCode::Aborted, format!("no answer from the terminal: {e}"))
}

impl Prompt for Terminal {
    fn ask(&self, question: &str) -> Result<String, OvError> {
        eprint!("{question}: ");
        std::io::stderr().flush().map_err(no_answer)?;
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).map_err(no_answer)? == 0 {
            return Err(OvError::new(OvErrorCode::Aborted, "no answer from the terminal"));
        }
        Ok(line.trim().to_owned())
    }

    fn secret(&self, question: &str) -> Result<Zeroizing<String>, OvError> {
        rpassword::prompt_password(format!("{question}: ")).map(Zeroizing::new).map_err(no_answer)
    }

    fn say(&self, line: &str) {
        eprintln!("{line}");
    }
}
