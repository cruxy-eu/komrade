//! `komrade_hq`: the desktop app of komrade.

use std::process::ExitCode;

#[cfg(target_os = "macos")]
mod mac {
    use std::path::PathBuf;
    use std::process::ExitCode;

    use clap::Parser;
    use komrade_dirs::KomradeDirs;
    use komrade_hq::Source;
    use komrade_hq::follow::FollowConfiguration;

    #[derive(Parser)]
    #[command(name = "komrade_hq")]
    #[command(about = "komrade HQ: the desktop app that shows what my sessions changed")]
    #[command(version)]
    struct Args {
        /// Unix socket of the daemon to follow [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
        #[arg(long, env = "KOMRADE_SOCKET", conflicts_with = "fixtures")]
        socket: Option<PathBuf>,

        /// Show the inbox that the app holds itself, and follow no daemon
        #[arg(long)]
        fixtures: bool,

        /// Draw the window into this image file, and quit
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "FILE")]
        screenshot: Option<PathBuf>,
    }

    pub fn main() -> ExitCode {
        let args = Args::parse();
        komrade_logging::init();
        let source = match (args.fixtures, args.socket) {
            (true, _) => Source::Fixtures,
            (false, Some(socket)) => Source::Daemon(FollowConfiguration::new(socket)),
            (false, None) => match KomradeDirs::from_env() {
                Ok(dirs) => Source::Daemon(FollowConfiguration::new(dirs.socket("daemon"))),
                Err(error) => {
                    eprintln!("komrade_hq: {error}");
                    return ExitCode::FAILURE;
                }
            },
        };
        #[cfg(feature = "screenshot")]
        let ran = match args.screenshot {
            Some(into) => komrade_hq::draw(source, into),
            None => komrade_hq::run(source),
        };
        #[cfg(not(feature = "screenshot"))]
        let ran = komrade_hq::run(source);
        match ran {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("komrade_hq: {error:?}");
                ExitCode::FAILURE
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn main() -> ExitCode {
    mac::main()
}

#[cfg(not(target_os = "macos"))]
fn main() -> ExitCode {
    eprintln!("komrade_hq: the window runs on macOS only, for now");
    ExitCode::FAILURE
}
