//! The daemon as a per-user service that starts at login and is restarted
//! when it stops: a launchd agent on macOS, a systemd user unit on Linux.

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("failed to write {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to remove {path}: {source}")]
    Remove {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to run {program}: {source}")]
    Spawn {
        program: String,
        source: std::io::Error,
    },
    #[error("{command} failed: {stderr}")]
    Command { command: String, stderr: String },
}

/// What the service runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonService {
    /// The `komrade` binary.
    pub program: PathBuf,
    /// Its arguments, starting with `daemon`.
    pub args: Vec<String>,
    /// The environment the daemon needs, such as the `PATH` holding `tmux`
    /// and `git`. A service does not inherit the shell's.
    pub env: Vec<(String, String)>,
    /// Where launchd writes the daemon's output. systemd keeps it in the
    /// journal.
    pub log: PathBuf,
}

impl DaemonService {
    /// The launchd agent definition.
    pub fn launchd_plist(&self) -> String {
        let arguments: String = std::iter::once(self.program.to_string_lossy().into_owned())
            .chain(self.args.iter().cloned())
            .map(|argument| format!("        <string>{}</string>\n", Self::xml(&argument)))
            .collect();
        let environment: String = self
            .env
            .iter()
            .map(|(name, value)| {
                format!(
                    "        <key>{}</key>\n        <string>{}</string>\n",
                    Self::xml(name),
                    Self::xml(value)
                )
            })
            .collect();
        let log = Self::xml(&self.log.to_string_lossy());
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{label}</string>
    <key>ProgramArguments</key>
    <array>
{arguments}    </array>
    <key>EnvironmentVariables</key>
    <dict>
{environment}    </dict>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>StandardOutPath</key>
    <string>{log}</string>
    <key>StandardErrorPath</key>
    <string>{log}</string>
</dict>
</plist>
"#,
            label = ServiceManager::LAUNCHD_LABEL,
        )
    }

    /// The systemd user unit.
    pub fn systemd_unit(&self) -> String {
        let command: Vec<String> = std::iter::once(self.program.to_string_lossy().into_owned())
            .chain(self.args.iter().cloned())
            .map(|argument| Self::systemd_quoted(&argument.replace('$', "$$")))
            .collect();
        let environment: String = self
            .env
            .iter()
            .map(|(name, value)| {
                format!(
                    "Environment={}\n",
                    Self::systemd_quoted(&format!("{name}={value}"))
                )
            })
            .collect();
        format!(
            "[Unit]\n\
             Description=komrade daemon\n\
             \n\
             [Service]\n\
             ExecStart={command}\n\
             {environment}\
             Restart=always\n\
             \n\
             [Install]\n\
             WantedBy=default.target\n",
            command = command.join(" "),
        )
    }

    fn xml(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    fn systemd_quoted(text: &str) -> String {
        let escaped = text
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%");
        format!("\"{escaped}\"")
    }
}

/// The service manager of this machine, and where it keeps the definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceManager {
    Launchd {
        /// `~/Library/LaunchAgents`.
        agents_dir: PathBuf,
        /// The user's numeric id, naming their `gui/<uid>` domain.
        uid: String,
    },
    Systemd {
        /// `~/.config/systemd/user`.
        units_dir: PathBuf,
    },
}

impl ServiceManager {
    pub const LAUNCHD_LABEL: &str = "eu.cruxy.komrade.daemon";
    pub const SYSTEMD_UNIT: &str = "komrade.service";

    /// The file defining the service.
    pub fn definition(&self) -> PathBuf {
        match self {
            Self::Launchd { agents_dir, .. } => {
                agents_dir.join(format!("{}.plist", Self::LAUNCHD_LABEL))
            }
            Self::Systemd { units_dir } => units_dir.join(Self::SYSTEMD_UNIT),
        }
    }

    /// Write the definition of `service` and start it, replacing a service
    /// installed before. Returns the definition's path.
    pub fn install(&self, service: &DaemonService) -> Result<PathBuf, ServiceError> {
        let definition = self.write_definition(service)?;
        match self {
            Self::Launchd { uid, .. } => {
                // Fails when no earlier service is loaded.
                let _ = Self::run("launchctl", &["bootout", &self.launchd_target(uid)]);
                Self::run(
                    "launchctl",
                    &[
                        "bootstrap",
                        &format!("gui/{uid}"),
                        &definition.to_string_lossy(),
                    ],
                )?;
            }
            Self::Systemd { .. } => {
                Self::run("systemctl", &["--user", "daemon-reload"])?;
                Self::run("systemctl", &["--user", "enable", Self::SYSTEMD_UNIT])?;
                Self::run("systemctl", &["--user", "restart", Self::SYSTEMD_UNIT])?;
            }
        }
        Ok(definition)
    }

    /// Stop the service and remove its definition. Returns the definition's
    /// path, or `None` when no service was installed.
    pub fn uninstall(&self) -> Result<Option<PathBuf>, ServiceError> {
        let definition = self.definition();
        if !definition.exists() {
            return Ok(None);
        }
        match self {
            Self::Launchd { uid, .. } => {
                // Fails when the service is not loaded.
                let _ = Self::run("launchctl", &["bootout", &self.launchd_target(uid)]);
            }
            Self::Systemd { .. } => {
                Self::run(
                    "systemctl",
                    &["--user", "disable", "--now", Self::SYSTEMD_UNIT],
                )?;
            }
        }
        std::fs::remove_file(&definition).map_err(|source| ServiceError::Remove {
            path: definition.clone(),
            source,
        })?;
        if matches!(self, Self::Systemd { .. }) {
            Self::run("systemctl", &["--user", "daemon-reload"])?;
        }
        Ok(Some(definition))
    }

    fn write_definition(&self, service: &DaemonService) -> Result<PathBuf, ServiceError> {
        let definition = self.definition();
        let content = match self {
            Self::Launchd { .. } => service.launchd_plist(),
            Self::Systemd { .. } => service.systemd_unit(),
        };
        Self::write(&definition, &content)?;
        if matches!(self, Self::Launchd { .. })
            && let Some(log_dir) = service.log.parent()
        {
            std::fs::create_dir_all(log_dir).map_err(|source| ServiceError::Write {
                path: log_dir.to_path_buf(),
                source,
            })?;
        }
        Ok(definition)
    }

    fn write(path: &Path, content: &str) -> Result<(), ServiceError> {
        let write = || {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(path, content)
        };
        write().map_err(|source| ServiceError::Write {
            path: path.to_path_buf(),
            source,
        })
    }

    fn launchd_target(&self, uid: &str) -> String {
        format!("gui/{uid}/{}", Self::LAUNCHD_LABEL)
    }

    fn run(program: &str, args: &[&str]) -> Result<(), ServiceError> {
        let output = Command::new(program)
            .args(args)
            .output()
            .map_err(|source| ServiceError::Spawn {
                program: program.to_string(),
                source,
            })?;
        if output.status.success() {
            return Ok(());
        }
        Err(ServiceError::Command {
            command: format!("{program} {}", args.join(" ")),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> DaemonService {
        DaemonService {
            program: PathBuf::from("/home/me/.cargo/bin/komrade"),
            args: vec![
                "daemon".to_string(),
                "--listen".to_string(),
                "127.0.0.1:8080".to_string(),
            ],
            env: vec![("PATH".to_string(), "/opt/bin:/usr/bin".to_string())],
            log: PathBuf::from("/home/me/data/komrade/daemon.log"),
        }
    }

    #[test]
    fn the_launchd_agent_runs_the_daemon_at_login_and_keeps_it_alive() {
        assert_eq!(
            service().launchd_plist(),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>eu.cruxy.komrade.daemon</string>
    <key>ProgramArguments</key>
    <array>
        <string>/home/me/.cargo/bin/komrade</string>
        <string>daemon</string>
        <string>--listen</string>
        <string>127.0.0.1:8080</string>
    </array>
    <key>EnvironmentVariables</key>
    <dict>
        <key>PATH</key>
        <string>/opt/bin:/usr/bin</string>
    </dict>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>StandardOutPath</key>
    <string>/home/me/data/komrade/daemon.log</string>
    <key>StandardErrorPath</key>
    <string>/home/me/data/komrade/daemon.log</string>
</dict>
</plist>
"#
        );
    }

    #[test]
    fn the_systemd_unit_runs_the_daemon_at_login_and_restarts_it() {
        assert_eq!(
            service().systemd_unit(),
            r#"[Unit]
Description=komrade daemon

[Service]
ExecStart="/home/me/.cargo/bin/komrade" "daemon" "--listen" "127.0.0.1:8080"
Environment="PATH=/opt/bin:/usr/bin"
Restart=always

[Install]
WantedBy=default.target
"#
        );
    }

    #[test]
    fn special_characters_are_escaped_in_both_definitions() {
        let service = DaemonService {
            args: vec!["daemon".to_string(), "--assets".to_string(), "/a&b/100% \"x\"".to_string()],
            ..service()
        };

        assert!(
            service
                .launchd_plist()
                .contains("<string>/a&amp;b/100% \"x\"</string>")
        );
        assert!(
            service
                .systemd_unit()
                .contains(r#""/a&b/100%% \"x\"""#)
        );
    }

    #[test]
    fn the_definition_is_written_where_the_manager_keeps_it() {
        let tmp = tempfile::tempdir().unwrap();
        let launchd = ServiceManager::Launchd {
            agents_dir: tmp.path().join("LaunchAgents"),
            uid: "501".to_string(),
        };
        let systemd = ServiceManager::Systemd {
            units_dir: tmp.path().join("systemd/user"),
        };
        let service = DaemonService {
            log: tmp.path().join("data/daemon.log"),
            ..service()
        };

        let plist = launchd.write_definition(&service).unwrap();
        let unit = systemd.write_definition(&service).unwrap();

        assert_eq!(
            plist,
            tmp.path().join("LaunchAgents/eu.cruxy.komrade.daemon.plist")
        );
        assert_eq!(
            std::fs::read_to_string(plist).unwrap(),
            service.launchd_plist()
        );
        assert!(tmp.path().join("data").is_dir());
        assert_eq!(unit, tmp.path().join("systemd/user/komrade.service"));
        assert_eq!(std::fs::read_to_string(unit).unwrap(), service.systemd_unit());
    }

    #[test]
    fn uninstalling_without_a_definition_does_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let systemd = ServiceManager::Systemd {
            units_dir: tmp.path().join("systemd/user"),
        };

        assert_eq!(systemd.uninstall().unwrap(), None);
    }
}
