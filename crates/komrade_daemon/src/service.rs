//! komrade's processes as per-user services that start at login: a launchd
//! agent on macOS, a systemd user unit on Linux.

use backon::{BlockingRetryable, ConstantBuilder};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("failed to write {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to read {path}: {source}")]
    Read {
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
    #[error(
        "systemd runs no services for you here, as in a container or after `su`: {reason}. `komrade daemon` runs without \
         a service, for as long as its terminal is open"
    )]
    NoSystemd { reason: String },
    #[error(
        "the service was not stopped: `{}` was changed, and systemd would end every terminal with the daemon. Have it \
         say `KillMode=process` below `[Service]`, and run `komrade daemon uninstall` again",
        path.display()
    )]
    WouldEndTerminals { path: PathBuf },
    #[error("{command} failed: {stderr}")]
    Command { command: String, stderr: String },
}

/// How long systemd waits before it starts a service again. After five starts within ten seconds it gives up for good,
/// which this never reaches: a daemon whose disk is away for a while comes back by itself.
const RESTART_SECONDS: u32 = 5;

/// Which of komrade's processes a service runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceKind {
    /// The daemon, restarted whenever it stops.
    Daemon,
    /// The menu bar item, restarted when it crashes but not when it is quit.
    MenuBar,
}

impl ServiceKind {
    pub fn launchd_label(self) -> &'static str {
        match self {
            Self::Daemon => "eu.cruxy.komrade.daemon",
            Self::MenuBar => "eu.cruxy.komrade.menubar",
        }
    }

    pub fn systemd_unit(self) -> &'static str {
        match self {
            Self::Daemon => "komrade.service",
            Self::MenuBar => "komrade-menubar.service",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Daemon => "komrade daemon",
            Self::MenuBar => "komrade menu bar item",
        }
    }

    /// The value of launchd's `KeepAlive`.
    fn launchd_keep_alive(self) -> &'static str {
        match self {
            Self::Daemon => "    <true/>\n",
            Self::MenuBar => {
                "    <dict>\n        <key>SuccessfulExit</key>\n        <false/>\n    </dict>\n"
            }
        }
    }

    /// The value of systemd's `Restart`.
    fn systemd_restart(self) -> &'static str {
        match self {
            Self::Daemon => "always",
            Self::MenuBar => "on-failure",
        }
    }

    /// The exit codes after which systemd does not start the service again, because it would end in the same way.
    fn systemd_stays_ended(self) -> String {
        match self {
            Self::Daemon => format!("RestartPreventExitStatus={}\n", Service::ARCHIVE_IS_NEWER),
            Self::MenuBar => String::new(),
        }
    }

    /// What systemd does with the other processes of the service when it ends one or loses one.
    ///
    /// The first terminal of a machine starts the tmux server, and when the daemon opens it, the server is in the control
    /// group of the daemon's service, with every terminal in it. By default systemd ends that whole group when the service
    /// stops, also for a restart, and stops the service when the kernel ends one process of the group for its memory.
    fn systemd_other_processes(self) -> &'static str {
        match self {
            Self::Daemon => "KillMode=process\nOOMPolicy=continue\n",
            Self::MenuBar => "",
        }
    }
}

/// What a service runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub kind: ServiceKind,
    /// The binary.
    pub program: PathBuf,
    /// Its arguments, such as `daemon` and what follows it.
    pub args: Vec<String>,
    /// The environment the process needs, such as the `PATH` holding `tmux`
    /// and `git`. A service does not inherit the shell's.
    pub env: Vec<(String, String)>,
    /// Where launchd writes the process's output. systemd keeps it in the
    /// journal.
    pub log: PathBuf,
}

impl Service {
    /// The exit code of a daemon whose archive a later komrade wrote. Only a later komrade can open that one, so nothing is
    /// won by starting this one again. It is `EX_DATAERR` of `sysexits.h`, and systemd shows it as `DATAERR`.
    pub const ARCHIVE_IS_NEWER: u8 = 65;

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
{keep_alive}    <key>StandardOutPath</key>
    <string>{log}</string>
    <key>StandardErrorPath</key>
    <string>{log}</string>
</dict>
</plist>
"#,
            label = self.kind.launchd_label(),
            keep_alive = self.kind.launchd_keep_alive(),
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
             Description={description}\n\
             \n\
             [Service]\n\
             ExecStart={command}\n\
             {environment}\
             Restart={restart}\n\
             RestartSec={RESTART_SECONDS}\n\
             {stays_ended}\
             {other_processes}\
             \n\
             [Install]\n\
             WantedBy=default.target\n",
            command = command.join(" "),
            description = self.kind.description(),
            restart = self.kind.systemd_restart(),
            stays_ended = self.kind.systemd_stays_ended(),
            other_processes = self.kind.systemd_other_processes(),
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

/// Whether systemd keeps the services of a user running while that user is not logged in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lingering {
    On,
    Off,
    /// `loginctl` did not say, or the services are not those of systemd.
    NotKnown,
}

impl Lingering {
    /// As `loginctl show-user --property=Linger` says it.
    fn said_by(loginctl: &str) -> Self {
        match loginctl.trim() {
            "Linger=yes" => Self::On,
            "Linger=no" => Self::Off,
            _ => Self::NotKnown,
        }
    }
}

/// What a service runs as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceProcess {
    Runs(u32),
    /// It does not run now, though it may be started again.
    Ended,
    /// The service manager could not be asked.
    NotKnown,
}

impl ServiceProcess {
    /// As the service manager `said` it, with the process as the number `name`.
    fn said_by(said: Option<&str>, name: &str) -> Self {
        match said.map(|said| named_number(said, name)) {
            // systemd names the process 0 while none runs, and launchd names none.
            Some(None | Some(0)) => Self::Ended,
            Some(Some(process)) => Self::Runs(process),
            None => Self::NotKnown,
        }
    }
}

/// What the definition of a service needs before systemd stops it, so that its other processes go on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum BeforeStop {
    Nothing,
    /// It has to be this.
    Rewritten {
        unit: String,
    },
    /// Somebody changed it, so that komrade cannot tell what else goes with it.
    Refused,
}

/// The service manager of this machine, and where it keeps the definitions.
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
    /// The file defining the service of `kind`.
    pub fn definition(&self, kind: ServiceKind) -> PathBuf {
        match self {
            Self::Launchd { agents_dir, .. } => {
                agents_dir.join(format!("{}.plist", kind.launchd_label()))
            }
            Self::Systemd { units_dir } => units_dir.join(kind.systemd_unit()),
        }
    }

    /// What the service of `kind` runs as now.
    pub fn process(&self, kind: ServiceKind) -> ServiceProcess {
        match self {
            Self::Launchd { uid, .. } => {
                let target = Self::launchd_target(uid, kind);
                ServiceProcess::said_by(
                    Self::said("launchctl", &["print", &target]).as_deref(),
                    "pid",
                )
            }
            Self::Systemd { .. } => {
                let unit = kind.systemd_unit();
                let asked = ["--user", "show", "--property=MainPID", unit];
                ServiceProcess::said_by(Self::said("systemctl", &asked).as_deref(), "MainPID")
            }
        }
    }

    /// Write the definition of `service` and start it, replacing a service
    /// installed before. Returns the definition's path.
    pub fn install(&self, service: &Service) -> Result<PathBuf, ServiceError> {
        // Before anything is written, so that nothing is left of an install that cannot be.
        if matches!(self, Self::Systemd { .. }) {
            Self::answers("systemctl")?;
        }
        let definition = self.write_definition(service)?;
        let unit = service.kind.systemd_unit();
        match self {
            Self::Launchd { uid, .. } => {
                let earlier = Self::launchd_target(uid, service.kind);
                // Fails when no earlier service is loaded.
                let _ = Self::run("launchctl", &["bootout", &earlier]);
                Self::gone(&earlier)?;
                Self::bootstrap(uid, &definition)?;
            }
            Self::Systemd { .. } => {
                Self::run("systemctl", &["--user", "daemon-reload"])?;
                Self::run("systemctl", &["--user", "enable", unit])?;
                Self::run("systemctl", &["--user", "restart", unit])?;
            }
        }
        Ok(definition)
    }

    /// Whether the services of this user go on without a login.
    pub fn lingering(&self) -> Lingering {
        match self {
            Self::Launchd { .. } => Lingering::NotKnown,
            Self::Systemd { .. } => {
                let said = Self::said("id", &["-u"]).and_then(|uid| {
                    Self::said("loginctl", &["show-user", uid.trim(), "--property=Linger"])
                });
                said.map_or(Lingering::NotKnown, |said| Lingering::said_by(&said))
            }
        }
    }

    /// Stop the service of `kind` and remove its definition. Returns the
    /// definition's path, or `None` when no service was installed.
    pub fn uninstall(&self, kind: ServiceKind) -> Result<Option<PathBuf>, ServiceError> {
        let definition = self.definition(kind);
        if !definition.exists() {
            return Ok(None);
        }
        match self {
            Self::Launchd { uid, .. } => {
                // Fails when the service is not loaded.
                let _ = Self::run("launchctl", &["bootout", &Self::launchd_target(uid, kind)]);
            }
            Self::Systemd { .. } => {
                let unit =
                    std::fs::read_to_string(&definition).map_err(|source| ServiceError::Read {
                        path: definition.clone(),
                        source,
                    })?;
                match Self::before_stop(&unit, kind) {
                    BeforeStop::Nothing => {}
                    BeforeStop::Rewritten { unit } => Self::write(&definition, &unit)?,
                    BeforeStop::Refused => {
                        return Err(ServiceError::WouldEndTerminals { path: definition });
                    }
                }
                // Also for one that was changed by hand since systemd read it.
                Self::run("systemctl", &["--user", "daemon-reload"])?;
                Self::run(
                    "systemctl",
                    &["--user", "disable", "--now", kind.systemd_unit()],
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

    /// What `unit`, the definition of a service of `kind`, needs before the service is stopped.
    ///
    /// Up to 0.1.0 komrade did not write there that the other processes of the service go on, and the tmux server may
    /// be one of them.
    fn before_stop(unit: &str, kind: ServiceKind) -> BeforeStop {
        const SERVICE: &str = "[Service]";
        let others = kind.systemd_other_processes();
        if others.is_empty() {
            return BeforeStop::Nothing;
        }
        let mut section = "";
        let mut kill_mode = None;
        for line in unit.lines().map(str::trim) {
            if line.starts_with('[') {
                section = line;
            } else if section == SERVICE
                && let Some((name, value)) = line.split_once('=')
                && name.trim_end() == "KillMode"
            {
                kill_mode = Some(value.trim_start());
            }
        }
        match kill_mode {
            Some("process" | "none") => return BeforeStop::Nothing,
            Some(_) => return BeforeStop::Refused,
            None => {}
        }
        let mut lines = unit.lines();
        let above: Vec<&str> = lines
            .by_ref()
            .take_while(|line| line.trim() != SERVICE)
            .collect();
        if above.len() == unit.lines().count() {
            return BeforeStop::Refused;
        }
        let above = above.iter().map(|line| format!("{line}\n"));
        let below = lines.map(|line| format!("{line}\n"));
        let service = format!("{SERVICE}\n{others}");
        BeforeStop::Rewritten {
            unit: above.chain([service]).chain(below).collect(),
        }
    }

    fn write_definition(&self, service: &Service) -> Result<PathBuf, ServiceError> {
        let definition = self.definition(service.kind);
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

    /// Wait until launchd no longer knows the service `target`: `bootout`
    /// returns before the service has stopped.
    fn gone(target: &str) -> Result<(), ServiceError> {
        let still_there = || match Self::run("launchctl", &["print", target]) {
            Ok(()) => Err(ServiceError::Command {
                command: format!("launchctl bootout {target}"),
                stderr: "the earlier service did not stop".to_string(),
            }),
            Err(_) => Ok(()),
        };
        still_there
            .retry(
                ConstantBuilder::new()
                    .with_delay(Duration::from_millis(250))
                    .with_max_times(120),
            )
            .call()
    }

    /// Load the service defined at `definition`.
    ///
    /// Right after an earlier service has gone, launchd may still refuse
    /// this with an input/output error; so it is asked again a few times,
    /// after that error only. It gives the same error for much that never
    /// passes, which is why this is short.
    fn bootstrap(uid: &str, definition: &Path) -> Result<(), ServiceError> {
        let domain = format!("gui/{uid}");
        let definition = definition.to_string_lossy();
        (|| Self::run("launchctl", &["bootstrap", &domain, &definition]))
            .retry(
                ConstantBuilder::new()
                    .with_delay(Duration::from_millis(250))
                    .with_max_times(8),
            )
            .when(Self::is_going_away)
            .call()
    }

    /// Whether `error` is what launchd says while an earlier service of the
    /// same name is not gone yet.
    fn is_going_away(error: &ServiceError) -> bool {
        matches!(error, ServiceError::Command { stderr, .. } if stderr.contains("Input/output error"))
    }

    fn launchd_target(uid: &str, kind: ServiceKind) -> String {
        format!("gui/{uid}/{}", kind.launchd_label())
    }

    /// Whether systemd serves the user, as `systemctl` says it.
    fn answers(systemctl: &str) -> Result<(), ServiceError> {
        Self::run(systemctl, &["--user", "show", "--property=Version"]).map_err(|error| {
            ServiceError::NoSystemd {
                reason: error.to_string(),
            }
        })
    }

    /// What `program` prints, when it ends well.
    fn said(program: &str, args: &[&str]) -> Option<String> {
        let output = Command::new(program).args(args).output().ok()?;
        let said = String::from_utf8_lossy(&output.stdout).into_owned();
        output.status.success().then_some(said)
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

/// The number that `text` gives `name` on a line of its own, as `MainPID=31` or `pid = 31`.
fn named_number(text: &str, name: &str) -> Option<u32> {
    let mut lines = text.lines().filter_map(|line| line.split_once('='));
    let (_, number) = lines.find(|(named, _)| named.trim() == name)?;
    number.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> Service {
        Service {
            kind: ServiceKind::Daemon,
            program: PathBuf::from("/home/me/.cargo/bin/komrade"),
            args: vec![
                "daemon".to_string(),
                "--listen".to_string(),
                "127.0.0.1:5667".to_string(),
            ],
            env: vec![("PATH".to_string(), "/opt/bin:/usr/bin".to_string())],
            log: PathBuf::from("/home/me/data/komrade/daemon.log"),
        }
    }

    #[test]
    fn lingering_is_known_only_when_loginctl_says_it() {
        assert_eq!(Lingering::said_by("Linger=yes\n"), Lingering::On);
        assert_eq!(Lingering::said_by("Linger=no\n"), Lingering::Off);
        for not_said in ["", "Linger=", "Failed to look up user 65533"] {
            assert_eq!(Lingering::said_by(not_said), Lingering::NotKnown);
        }
        let launchd = ServiceManager::Launchd {
            agents_dir: PathBuf::from("/Users/me/Library/LaunchAgents"),
            uid: "501".to_string(),
        };
        assert_eq!(launchd.lingering(), Lingering::NotKnown);
    }

    #[test]
    fn the_process_of_a_service_is_read_from_what_either_manager_prints() {
        let launchd = "gui/501/eu.cruxy.komrade.daemon = {\n\tactive count = 1\n\tpid = 31\n}\n";
        let waits = "gui/501/eu.cruxy.komrade.daemon = {\n\tactive count = 0\n}\n";
        for (said, name, process) in [
            (Some(launchd), "pid", ServiceProcess::Runs(31)),
            (Some(waits), "pid", ServiceProcess::Ended),
            (Some("MainPID=31\n"), "MainPID", ServiceProcess::Runs(31)),
            (Some("MainPID=0\n"), "MainPID", ServiceProcess::Ended),
            (None, "MainPID", ServiceProcess::NotKnown),
        ] {
            assert_eq!(ServiceProcess::said_by(said, name), process, "{said:?}");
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
        <string>127.0.0.1:5667</string>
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
ExecStart="/home/me/.cargo/bin/komrade" "daemon" "--listen" "127.0.0.1:5667"
Environment="PATH=/opt/bin:/usr/bin"
Restart=always
RestartSec=5
RestartPreventExitStatus=65
KillMode=process
OOMPolicy=continue

[Install]
WantedBy=default.target
"#
        );
    }

    #[test]
    fn a_daemon_that_stops_takes_no_terminal_with_it() {
        let unit = service().systemd_unit();
        let in_the_service: Vec<&str> = unit
            .lines()
            .skip_while(|line| *line != "[Service]")
            .take_while(|line| *line != "[Install]")
            .collect();

        assert!(in_the_service.contains(&"KillMode=process"), "{unit}");
        assert!(in_the_service.contains(&"OOMPolicy=continue"), "{unit}");
    }

    #[test]
    fn the_menu_bar_item_is_restarted_after_a_crash_but_not_after_quitting() {
        let service = Service {
            kind: ServiceKind::MenuBar,
            program: PathBuf::from("/home/me/.cargo/bin/komrade-menubar"),
            args: Vec::new(),
            env: Vec::new(),
            log: PathBuf::from("/home/me/data/komrade/menubar.log"),
        };

        assert_eq!(
            service.launchd_plist(),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>eu.cruxy.komrade.menubar</string>
    <key>ProgramArguments</key>
    <array>
        <string>/home/me/.cargo/bin/komrade-menubar</string>
    </array>
    <key>EnvironmentVariables</key>
    <dict>
    </dict>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <dict>
        <key>SuccessfulExit</key>
        <false/>
    </dict>
    <key>StandardOutPath</key>
    <string>/home/me/data/komrade/menubar.log</string>
    <key>StandardErrorPath</key>
    <string>/home/me/data/komrade/menubar.log</string>
</dict>
</plist>
"#
        );
        assert!(service.systemd_unit().contains("Restart=on-failure\n"));
        assert!(!service.systemd_unit().contains("KillMode"));
    }

    #[test]
    fn special_characters_are_escaped_in_both_definitions() {
        let service = Service {
            args: vec![
                "daemon".to_string(),
                "--socket".to_string(),
                "/a&b/100% \"x\"".to_string(),
            ],
            ..service()
        };

        assert!(
            service
                .launchd_plist()
                .contains("<string>/a&amp;b/100% \"x\"</string>")
        );
        assert!(service.systemd_unit().contains(r#""/a&b/100%% \"x\"""#));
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
        let service = Service {
            log: tmp.path().join("data/daemon.log"),
            ..service()
        };

        let plist = launchd.write_definition(&service).unwrap();
        let unit = systemd.write_definition(&service).unwrap();

        assert_eq!(
            plist,
            tmp.path()
                .join("LaunchAgents/eu.cruxy.komrade.daemon.plist")
        );
        assert_eq!(
            std::fs::read_to_string(plist).unwrap(),
            service.launchd_plist()
        );
        assert!(tmp.path().join("data").is_dir());
        assert_eq!(unit, tmp.path().join("systemd/user/komrade.service"));
        assert_eq!(
            std::fs::read_to_string(unit).unwrap(),
            service.systemd_unit()
        );
    }

    #[test]
    fn only_the_error_of_a_service_going_away_is_worth_asking_again() {
        let command = |stderr: &str| ServiceError::Command {
            command: "launchctl bootstrap".to_string(),
            stderr: stderr.to_string(),
        };

        assert!(ServiceManager::is_going_away(&command(
            "Bootstrap failed: 5: Input/output error"
        )));
        assert!(!ServiceManager::is_going_away(&command(
            "Bootstrap failed: 22: Invalid argument"
        )));
    }

    #[test]
    fn a_service_of_an_older_komrade_takes_no_terminal_with_it_when_it_is_removed() {
        let new = service().systemd_unit();
        let older = new.replace("KillMode=process\nOOMPolicy=continue\n", "");
        assert_ne!(older, new);

        let before = |unit: &str| ServiceManager::before_stop(unit, ServiceKind::Daemon);
        let BeforeStop::Rewritten { unit } = before(&older) else {
            panic!("it ends the terminals as it is");
        };
        assert!(unit.contains("[Service]\nKillMode=process\n"), "{unit}");
        assert_eq!(before(&unit), BeforeStop::Nothing);
        assert_eq!(before(&new), BeforeStop::Nothing);
        let menu_bar = ServiceManager::before_stop(&older, ServiceKind::MenuBar);
        assert_eq!(menu_bar, BeforeStop::Nothing);
    }

    #[test]
    fn a_unit_that_was_changed_by_hand_is_mended_or_not_stopped_and_never_ends_a_terminal() {
        let before = |unit: &str| ServiceManager::before_stop(unit, ServiceKind::Daemon);
        for (unit, mended) in [
            (
                "[Service]\n# KillMode=process\nExecStart=komrade\n",
                "[Service]\nKillMode=process\nOOMPolicy=continue\n# KillMode=process\nExecStart=komrade\n",
            ),
            (
                "# [Service]\n[Service] \nExecStart=komrade",
                "# [Service]\n[Service]\nKillMode=process\nOOMPolicy=continue\nExecStart=komrade\n",
            ),
        ] {
            let unit = before(unit);
            let mended = mended.to_owned();
            assert_eq!(unit, BeforeStop::Rewritten { unit: mended });
        }
        for unit in [
            "[Service]\nKillMode=process\nKillMode=mixed\n",
            "[Service]\nKillMode = control-group\n",
            "ExecStart=komrade\n",
            "",
        ] {
            assert_eq!(before(unit), BeforeStop::Refused, "{unit}");
        }
        let own = "[Service]\nKillMode = process\n";
        assert_eq!(before(own), BeforeStop::Nothing);

        let path = "/units/komrade.service".into();
        let said = ServiceError::WouldEndTerminals { path }.to_string();
        assert!(said.contains("`/units/komrade.service`"), "{said}");
        assert!(said.contains("`KillMode=process`"), "{said}");
    }

    #[test]
    fn where_systemd_does_not_answer_the_daemon_without_a_service_is_named() {
        ServiceManager::answers("true").expect("it answers");
        for systemctl in ["false", "/nowhere/systemctl"] {
            let said = ServiceManager::answers(systemctl).unwrap_err().to_string();
            assert!(said.contains("`komrade daemon`"), "{said}");
        }
    }

    #[test]
    fn uninstalling_without_a_definition_does_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let systemd = ServiceManager::Systemd {
            units_dir: tmp.path().join("systemd/user"),
        };

        assert_eq!(systemd.uninstall(ServiceKind::Daemon).unwrap(), None);
    }
}
