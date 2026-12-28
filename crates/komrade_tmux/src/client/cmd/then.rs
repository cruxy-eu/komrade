use super::*;

/// One tmux command and then another, in one call: the server handles no key between the two. The second one does not run
/// when the first one fails.
pub struct Then<A, B>(pub A, pub B);

impl<A: HasBackend, B> HasBackend for Then<A, B> {
    type B = A::B;
    fn backend(&self) -> &A::B {
        self.0.backend()
    }
}

impl<A: Args, B: Args> Args for Then<A, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        self.0.apply(builder);
        builder.arg(";");
        self.1.apply(builder);
    }
}

impl<A: Cmd<Output = ()>, B: Cmd<Output = ()>> Cmd for Then<A, B> {
    type Output = ();

    fn handle(process: CmdProcess) -> Result<(), TmuxError> {
        succeeded(process)
    }
}
