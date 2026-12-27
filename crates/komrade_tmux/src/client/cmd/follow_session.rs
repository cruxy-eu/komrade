use super::*;

/// attach-session [-E] [-f flags] [-t target-session] ; set-option [-saF] option value
///
/// Attach a client that draws a stream to an existing session, and write its process down in the option of the server
/// called `marked_in`. Both are one line of commands, so tmux runs nothing in between: nobody sees the client without
/// its mark. It runs in a terminal of its own, so it is started and not executed.
pub struct FollowSession {
    target: String,
    marked_in: String,
    ignore_size: bool,
}

impl FollowSession {
    /// What whoever draws the stream can draw: tmux turns other colours into what a terminal is known to have.
    const FEATURES: &str = "256,RGB";

    pub fn new(target: &str, marked_in: &str) -> Self {
        Self {
            target: target.to_string(),
            marked_in: marked_in.to_string(),
            ignore_size: false,
        }
    }

    /// Leave the size of the session to the other clients (`-f ignore-size`). tmux does so while any client without the
    /// flag is attached to the server, whichever session that shows.
    pub fn ignore_size(mut self) -> Self {
        self.ignore_size = true;
        self
    }
}

impl Args for FollowSession {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        // `-N` starts no server when none runs.
        builder.arg("-N").arg("-T").arg(Self::FEATURES);
        // Without `-E` the session takes over variables such as `SSH_AUTH_SOCK` from the environment of the client, and
        // loses those that the client lacks. A client of a daemon lacks them all.
        builder.arg("attach-session").arg("-E");
        if self.ignore_size {
            builder.arg("-f").arg("ignore-size");
        }
        builder.arg("-t").arg(&self.target);
        builder.arg(";");
        builder.arg("set-option").arg("-saF").arg(&self.marked_in);
        builder.arg(" #{client_pid} ");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::ArgCapture;

    fn args(follow: &FollowSession) -> String {
        let mut captured = ArgCapture::new();
        captured.with(follow);
        captured.args.join("|")
    }

    #[test]
    fn a_client_is_marked_in_the_same_line_that_attaches_it() {
        let follow = FollowSession::new("$3:", "@marked");

        assert_eq!(
            args(&follow),
            "-N|-T|256,RGB|attach-session|-E|-t|$3:|;|set-option|-saF|@marked| #{client_pid} "
        );
        assert!(args(&follow.ignore_size()).contains("|-E|-f|ignore-size|-t|$3:|"));
    }
}
