//! How a command prints its lines.

use std::fmt::Arguments;
use std::io::{ErrorKind, Write};

/// As the one of the standard library, which panics once whatever read the lines is gone, as `head` is after its last
/// one. A command goes on then: it may have more to do than to print, and its exit code says how that went.
macro_rules! println {
    () => {
        $crate::out::line(::std::format_args!(""))
    };
    ($($what:tt)*) => {
        $crate::out::line(::std::format_args!($($what)*))
    };
}

/// Prints `what` as a line of its own.
#[cfg(not(test))]
pub fn line(what: Arguments<'_>) {
    write_line(std::io::stdout().lock(), what);
}

/// Prints `what` where the test harness catches it.
#[cfg(test)]
pub fn line(what: Arguments<'_>) {
    std::println!("{what}");
}

fn write_line(mut to: impl Write, what: Arguments<'_>) {
    match writeln!(to, "{what}") {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => {
            panic!("failed printing to stdout: {error}")
        }
        Ok(()) | Err(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    /// What nothing can be written to, for the reason that it has.
    struct Refuses(ErrorKind);

    impl Write for Refuses {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(self.0.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_line_that_nobody_reads_is_left_out() {
        write_line(Refuses(ErrorKind::BrokenPipe), format_args!("one"));
    }

    #[test]
    #[should_panic(expected = "failed printing to stdout")]
    fn a_line_that_a_full_disk_does_not_take_is_no_silence() {
        write_line(Refuses(ErrorKind::StorageFull), format_args!("one"));
    }
}
