//! Which files a tool wrote, told by their path: a lockfile, a minified script, code that a compiler emits.
//!
//! Nobody reads such a file line by line, so its diff starts collapsed, as it does on a forge.
//! A repository can say more with `linguist-generated` in its `.gitattributes`. The app reads no repository yet,
//! so the path is all it goes by.

/// One way in which a path tells that a tool wrote the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeneratedPath {
    /// The file is called so, in any folder: `Cargo.lock`.
    Named(&'static str),
    /// The name of the file ends so: `.min.js`.
    Ending(&'static str),
}

/// Every path that tells that a tool wrote the file.
pub const GENERATED: [GeneratedPath; 31] = [
    GeneratedPath::Named("Cargo.lock"),
    GeneratedPath::Named("package-lock.json"),
    GeneratedPath::Named("npm-shrinkwrap.json"),
    GeneratedPath::Named("yarn.lock"),
    GeneratedPath::Named("pnpm-lock.yaml"),
    GeneratedPath::Named("bun.lock"),
    GeneratedPath::Named("bun.lockb"),
    GeneratedPath::Named("deno.lock"),
    GeneratedPath::Named("go.sum"),
    GeneratedPath::Named("Gemfile.lock"),
    GeneratedPath::Named("composer.lock"),
    GeneratedPath::Named("poetry.lock"),
    GeneratedPath::Named("uv.lock"),
    GeneratedPath::Named("Pipfile.lock"),
    GeneratedPath::Named("pdm.lock"),
    GeneratedPath::Named("flake.lock"),
    GeneratedPath::Named("Podfile.lock"),
    GeneratedPath::Named("Package.resolved"),
    GeneratedPath::Named("gradle.lockfile"),
    GeneratedPath::Named("packages.lock.json"),
    GeneratedPath::Named("mix.lock"),
    GeneratedPath::Named("pubspec.lock"),
    GeneratedPath::Named("MODULE.bazel.lock"),
    GeneratedPath::Ending(".min.js"),
    GeneratedPath::Ending(".min.css"),
    GeneratedPath::Ending(".js.map"),
    GeneratedPath::Ending(".css.map"),
    GeneratedPath::Ending(".pb.go"),
    GeneratedPath::Ending("_pb2.py"),
    GeneratedPath::Ending(".g.dart"),
    GeneratedPath::Ending(".designer.cs"),
];

/// Whether the path of a file tells that a tool wrote it, by [`GENERATED`].
pub fn is_generated(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    GENERATED.iter().any(|generated| match generated {
        GeneratedPath::Named(named) => name == *named,
        GeneratedPath::Ending(ending) => name.ends_with(ending),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lockfile_is_generated_in_any_folder() {
        assert!(is_generated("Cargo.lock"));
        assert!(is_generated("web/package-lock.json"));
        assert!(is_generated("services/api/go.sum"));
        assert!(is_generated("pnpm-lock.yaml"));
        assert!(is_generated("yarn.lock"));
    }

    #[test]
    fn what_a_tool_emits_is_generated_by_the_end_of_its_name() {
        assert!(is_generated("static/app.min.js"));
        assert!(is_generated("static/app.js.map"));
        assert!(is_generated("api/orders.pb.go"));
    }

    #[test]
    fn a_file_that_only_looks_like_one_is_not_generated() {
        assert!(!is_generated("Cargo.toml"));
        assert!(!is_generated("src/lock.rs"));
        assert!(!is_generated("docs/yarn.lock.md"));
        assert!(!is_generated("Cargo.lock/notes.txt"));
        assert!(!is_generated("cargo.lock"), "a name is told by its case");
        assert!(!is_generated("src/min.js"));
    }
}
