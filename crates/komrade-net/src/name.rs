use komrade_kernel::MachineName;

use crate::MachineId;

/// The names the mesh makes for the machines that pair with this one.
pub trait MachineNameExt: Sized {
    /// The name closest to `text`, which is what a machine calls itself
    /// and so can be anything.
    fn closest_to(text: &str) -> Self;

    /// This name with the start of `id`, for when another machine has it.
    fn of(&self, id: MachineId) -> Self;
}

/// The start of an id, and what parts it from the name.
const ID_PART: usize = 9;

/// What a machine is called when nothing of what it calls itself is typable.
const FALLBACK: &str = "machine";

impl MachineNameExt for MachineName {
    fn closest_to(text: &str) -> Self {
        let name: String = text
            .chars()
            .map(|c| if is_char(c) { c } else { '-' })
            .collect();
        let name = name.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        name.get(..name.len().min(MachineName::LONGEST))
            .and_then(|name| MachineName::new(name).ok())
            .unwrap_or_else(fallback)
    }

    fn of(&self, id: MachineId) -> Self {
        let id = id.to_string();
        let name = self.as_str();
        let name = &name[..name.len().min(MachineName::LONGEST - ID_PART)];
        MachineName::new(&format!("{name}-{}", &id[..ID_PART - 1])).unwrap_or_else(|_| fallback())
    }
}

fn is_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
}

fn fallback() -> MachineName {
    MachineName::new(FALLBACK).expect("the fallback is a machine name")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Identity;

    #[test]
    fn what_a_machine_calls_itself_is_made_typable() {
        assert_eq!(MachineName::closest_to("Tom's MacBook"), "Tom-s-MacBook");
        assert_eq!(MachineName::closest_to(".local"), "local");
        assert_eq!(MachineName::closest_to(".."), "machine");
        assert_eq!(MachineName::closest_to(""), "machine");
    }

    #[test]
    fn a_name_with_the_start_of_an_id_is_still_a_name() {
        let id = Identity::generate().id();
        let name = "laptop".parse::<MachineName>().unwrap().of(id);

        assert_eq!(name, format!("laptop-{}", &id.to_string()[..8]).as_str());
        assert_eq!(name.as_str().parse::<MachineName>().unwrap(), name);
    }

    #[test]
    fn a_name_is_never_longer_than_a_host_name() {
        let long = "a".repeat(16 * 1024);
        let id = Identity::generate().id();

        assert!(long.parse::<MachineName>().is_err());
        let closest = MachineName::closest_to(&long);
        assert_eq!(closest.as_str().len(), 63);
        assert_eq!(closest.of(id).as_str().len(), 63);
        assert!(closest.of(id).as_str().parse::<MachineName>().is_ok());
    }

    #[test]
    fn a_name_that_is_none_is_not_read_from_a_file() {
        #[derive(Debug, serde::Deserialize)]
        struct Named {
            #[allow(dead_code)]
            name: MachineName,
        }

        assert!(toml::from_str::<Named>("name = \"devbox\"").is_ok());
        assert!(toml::from_str::<Named>("name = \"dev box\"").is_err());
        assert!(toml::from_str::<Named>("name = \"..\"").is_err());
    }
}
