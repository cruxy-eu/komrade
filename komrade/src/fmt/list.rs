use komrade_machine::prelude::*;
use std::io::{self, Write};

pub trait WriteList {
    /// Writes the list to the provided destination.
    fn write_list<W: Write>(&self, f: &mut W) -> io::Result<()>;
}

impl WriteList for [Session] {
    fn write_list<W: Write>(&self, f: &mut W) -> io::Result<()> {
        for session in self {
            let short_id = session.short_id();
            let dir_name = session.dir_name().unwrap_or("-");
            let branch = session.branch();
            writeln!(f, "  {short_id} {dir_name} ({branch})")?;
        }
        Ok(())
    }
}
