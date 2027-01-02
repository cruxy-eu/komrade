use super::*;

/// if-shell -F format "set-option -s option 'to'" "display-message -p changed"
///
/// Set an option of the server that holds processes to `to`, but only while it is still `from`, as it was read. tmux does
/// both at once, so what another komrade writes meanwhile stays.
///
/// What is written is not read from a format: one that tmux had no time for would be empty, and so would the option.
/// Two halves of a comparison that it had no time for are the same, so the process of the server stands behind it, which
/// is then missing, and nothing is set.
pub struct SwapOption<'b, B: Backend> {
    backend: &'b B,
    option: String,
    from: String,
    to: String,
}

impl<'b, B: Backend> SwapOption<'b, B> {
    /// `from` and `to` are numbers and spaces: nothing in them means anything to tmux.
    pub fn new(backend: &'b B, option: &str, from: &str, to: &str) -> Self {
        Self {
            backend,
            option: option.to_string(),
            from: from.to_string(),
            to: to.to_string(),
        }
    }
}

impl<B: Backend> HasBackend for SwapOption<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for SwapOption<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        let Self {
            option, from, to, ..
        } = self;
        builder.arg("if-shell").arg("-F");
        builder.arg(&format!("#{{?#{{==:#{{{option}}},{from}}},#{{pid}},}}"));
        builder.arg(&format!("set-option -s {option} '{to}'"));
        builder.arg("display-message -p changed");
    }
}

impl<B: Backend> Cmd for SwapOption<'_, B> {
    type Output = Swapped;

    fn handle(process: CmdProcess) -> Result<Swapped, TmuxError> {
        Ok(match printed_line(process)? {
            None => Swapped::Set,
            Some(_) => Swapped::Changed,
        })
    }
}

/// What came of a [`SwapOption`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swapped {
    Set,
    /// It is not what was read any more, or tmux had no time to compare it. Nothing was set.
    Changed,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn the_option_is_set_as_text_while_it_is_what_was_read() {
        let backend = MockBackend::new();
        let swapped = SwapOption::new(&backend, "@marked", " 40  41 ", " 41 ").execute();
        assert_eq!(swapped.unwrap(), Swapped::Set);
        assert_eq!(
            backend.last_args(),
            [
                "if-shell",
                "-F",
                "#{?#{==:#{@marked}, 40  41 },#{pid},}",
                "set-option -s @marked ' 41 '",
                "display-message -p changed",
            ]
        );
    }
}
