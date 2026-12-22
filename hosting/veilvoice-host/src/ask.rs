// SPDX-License-Identifier: GPL-3.0-or-later
//! Asking before anything leaves the program.
//!
//! Every network request, and every change to the system such as a firewall
//! rule, goes through a [`Question`] first. A question always says three
//! things: what will happen, why it is needed, and what you get from it. The
//! terminal, the window and unattended VPS use each answer it in their own
//! way, through [`Ask`].

use std::io::{BufRead, Write};

/// One thing the program wants to do, described for the person deciding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// What will happen, in one line.
    pub action: String,
    /// Why it is needed.
    pub why: String,
    /// What you get from it, and anything it costs you.
    pub gives: String,
}

/// Something that can answer a [`Question`].
pub trait Ask {
    /// Returns true only when the answer is yes.
    fn ask(&self, question: &Question) -> bool;
}

/// Asks in a terminal and reads a yes or no.
///
/// Anything other than an explicit yes is a no, including an empty line and
/// the end of input, so a closed or redirected stdin can never approve
/// anything.
pub struct Terminal;

impl Ask for Terminal {
    fn ask(&self, question: &Question) -> bool {
        let stdin = std::io::stdin();
        let mut input = stdin.lock();
        let mut output = std::io::stdout();
        ask_lines(question, &mut input, &mut output)
    }
}

/// The terminal question, over any input and output, so it can be tested.
pub fn ask_lines(question: &Question, input: &mut impl BufRead, output: &mut impl Write) -> bool {
    let _ = writeln!(output, "\n{}", question.action);
    let _ = writeln!(output, "  Why: {}", question.why);
    let _ = writeln!(output, "  You get: {}", question.gives);
    let _ = write!(output, "Allow this? [y/N] ");
    let _ = output.flush();
    let mut line = String::new();
    match input.read_line(&mut line) {
        Ok(0) | Err(_) => false,
        Ok(_) => is_yes(&line),
    }
}

/// Whether a typed answer means yes.
pub fn is_yes(answer: &str) -> bool {
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// Approves in advance, for unattended use such as a VPS service.
///
/// It still prints each question, so the service log shows every request
/// that was made and why.
pub struct InAdvance;

impl Ask for InAdvance {
    fn ask(&self, question: &Question) -> bool {
        println!(
            "{} (approved in advance with --allow-network)",
            question.action
        );
        println!("  Why: {}", question.why);
        true
    }
}

/// Says no to everything. Used where nobody is there to ask.
pub struct Refuse;

impl Ask for Refuse {
    fn ask(&self, _question: &Question) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question() -> Question {
        Question {
            action: "Fetch from GitHub".into(),
            why: "To find the newest release".into(),
            gives: "The current site".into(),
        }
    }

    #[test]
    fn only_an_explicit_yes_approves() {
        for yes in ["y", "Y", "yes", " YES \n"] {
            assert!(is_yes(yes), "{yes:?} should approve");
        }
        for no in ["", "n", "no", "yep", "sure", "\n", "y es"] {
            assert!(!is_yes(no), "{no:?} should not approve");
        }
    }

    #[test]
    fn the_terminal_question_states_why_and_what_you_get() {
        let mut input = std::io::Cursor::new("y\n");
        let mut output = Vec::new();
        assert!(ask_lines(&question(), &mut input, &mut output));
        let shown = String::from_utf8(output).unwrap();
        assert!(shown.contains("Fetch from GitHub"));
        assert!(shown.contains("Why: To find the newest release"));
        assert!(shown.contains("You get: The current site"));
    }

    #[test]
    fn end_of_input_is_a_no() {
        let mut input = std::io::Cursor::new("");
        let mut output = Vec::new();
        assert!(!ask_lines(&question(), &mut input, &mut output));
    }

    #[test]
    fn refuse_never_approves() {
        assert!(!Refuse.ask(&question()));
    }
}
