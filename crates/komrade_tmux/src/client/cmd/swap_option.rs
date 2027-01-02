use super::*;

/// if-shell -F format "set-option -s option 'to'"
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
    }
}

impl<B: Backend> Cmd for SwapOption<'_, B> {
    type Output = ();

    fn handle(process: CmdProcess) -> Result<(), TmuxError> {
        succeeded(process)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn the_option_is_set_as_text_while_it_is_what_was_read() {
        let backend = MockBackend::new();
        SwapOption::new(&backend, "@marked", " 40  41 ", " 41 ")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            [
                "if-shell",
                "-F",
                "#{?#{==:#{@marked}, 40  41 },#{pid},}",
                "set-option -s @marked ' 41 '",
            ]
        );
    }
}
