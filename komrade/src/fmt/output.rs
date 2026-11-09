use crate::fmt::table::Table;
use clap::ValueEnum;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    Table,
    Json,
    Name,
}

/// Something `komrade` can print in every [`OutputFormat`].
pub trait Output {
    const KIND: &'static str;
    type Record: Serialize;

    fn table(&self) -> Table;
    fn records(&self) -> Vec<Self::Record>;
    fn names(&self) -> Vec<String>;
}

impl OutputFormat {
    pub fn print<T: Output + ?Sized>(self, value: &T) -> Result<(), serde_json::Error> {
        match self {
            Self::Table => {
                let table = value.table();
                if table.is_empty() {
                    println!("No {} found", T::KIND);
                } else {
                    table.print();
                }
            }
            Self::Json => {
                println!("{}", serde_json::to_string_pretty(&value.records())?);
            }
            Self::Name => {
                for name in value.names() {
                    println!("{name}");
                }
            }
        }
        Ok(())
    }
}
