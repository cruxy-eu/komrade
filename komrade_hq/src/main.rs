//! `komrade_hq`: the desktop app of komrade.

use std::process::ExitCode;

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};
    use std::process::ExitCode;

    use clap::Parser;
    use komrade_dirs::KomradeDirs;
    use komrade_hq::follow::FollowConfiguration;
    use komrade_hq::one_window::{Found, Outcome, Started, outcome};
    use komrade_hq::seat::{self, Place, Seat, SeatConfiguration, SeatFiles};
    use komrade_hq::{KeptIn, Source};

    /// How `--bring-to-front` ends when no window is open, and when the one that is open does not answer. `komrade hq` knows
    /// them too.
    const NONE_IS_OPEN: u8 = 3;
    const DOES_NOT_ANSWER: u8 = 4;

    #[derive(Parser)]
    #[command(name = "komrade_hq")]
    #[command(about = "komrade HQ: the desktop app that shows what my sessions changed")]
    #[command(version)]
    struct Args {
        /// Unix socket of the daemon to follow [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
        #[arg(long, env = "KOMRADE_SOCKET", conflicts_with = "fixtures")]
        socket: Option<PathBuf>,

        /// Bring the window that is open for the same daemon to the front, and open none. It ends with 3 when none is open,
        /// and with 4 when that one does not answer
        #[arg(long, conflicts_with = "fixtures")]
        bring_to_front: bool,

        /// Show the inbox that the app holds itself, and follow no daemon
        #[arg(long)]
        fixtures: bool,

        /// With `--fixtures`, make the change of the first row as large as a pull request gets: 1,000 files and
        /// 100,000 changed lines
        #[cfg(feature = "screenshot")]
        #[arg(long, requires = "fixtures")]
        large: bool,

        /// With `--fixtures`, show the inbox of a machine with no project
        #[cfg(feature = "screenshot")]
        #[arg(long, requires = "fixtures", conflicts_with = "large")]
        without_project: bool,

        /// With `--fixtures`, show an inbox with three sessions in the workspace that is selected first
        #[cfg(feature = "screenshot")]
        #[arg(long, requires = "fixtures", conflicts_with_all = ["large", "without_project"])]
        three_sessions: bool,

        /// With `--fixtures`, what comes of adopting a worktree: `unanswered` or `refused`. It is only shown otherwise
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "OUTCOME", requires = "fixtures", conflicts_with_all = ["large", "without_project"], value_parser = adopting)]
        adopting: Option<komrade_hq::hq::fixtures::Adopting>,

        /// With `--fixtures`, what comes of ending a workspace: `unanswered`, `holds-work`, `holds-much` or `holds-more`. Nothing ends otherwise
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "OUTCOME", requires = "fixtures", conflicts_with_all = ["large", "without_project"], value_parser = ending)]
        ending: Option<komrade_hq::hq::fixtures::Ending>,

        /// Draw the window into this image file, with nothing on the screen, and quit
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "FILE")]
        screenshot: Option<PathBuf>,

        /// The size of the window that is drawn, in points: `900x400`
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "WIDTHxHEIGHT", requires = "screenshot", value_parser = size)]
        size: Option<(f32, f32)>,

        /// How the diff is laid out before the window is drawn: `unified` or `split`
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "LAYOUT", requires = "screenshot", value_parser = style)]
        diff: Option<komrade_hq_change::DiffStyle>,

        /// Open the overview of the change after the keys, `over` the code or in its `place`
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "WHERE", requires = "screenshot", value_parser = overview)]
        overview: Option<komrade_hq_change::OverviewLayout>,

        /// Which files of a change are listed before the window is drawn: `new`, or `all`
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "FILES", requires = "screenshot", value_parser = shows)]
        changed: Option<komrade_hq_change::Shows>,

        /// Which workspaces the list has before the window is drawn: `inbox`, the ones that need me, or `all`
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "ITEMS", requires = "screenshot", value_parser = filter)]
        inbox: Option<komrade_hq_inbox::Filter>,

        /// What comes of creating a workspace over the fixtures: `unanswered`, `text-unanswered`,
        /// `session-not-started` or `agent-not-started`
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "OUTCOME", requires = "screenshot", requires = "fixtures", value_parser = creating)]
        creating: Option<komrade_hq::hq::fixtures::Creating>,

        /// What the terminal of each session shows over the fixtures: `agent`, `shell`, `looks`, `selected`, `connecting`,
        /// `lost` or `ended`
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "SCENE", requires = "screenshot", requires = "fixtures", value_parser = terminal)]
        terminal: Option<komrade_hq::hq::fixtures::TerminalScene>,

        /// Collapse this heading of the list before the window is drawn: `platform`, or `platform/0.19` with folders
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "HEADING", requires = "screenshot", value_parser = heading)]
        collapse: Option<komrade_hq_inbox::HeadingId>,

        /// Open Display options in the palette before the window is drawn
        #[cfg(feature = "screenshot")]
        #[arg(long, requires = "screenshot")]
        display_options: bool,

        /// Open the list of the factories before the window is drawn
        #[cfg(feature = "screenshot")]
        #[arg(long, requires = "screenshot")]
        factories: bool,

        /// Open the Walkie Talkie on `unread` or `all` of its safehouses before the window is drawn
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "FILTER", requires = "screenshot", value_parser = mail_filter)]
        mail: Option<komrade_hq_mail::Filter>,

        /// Open the journal before the window is drawn
        #[cfg(feature = "screenshot")]
        #[arg(long, requires = "screenshot")]
        journal: bool,

        /// With `--fixtures`, open the questions before the window is drawn, with `each-kind` of them, with `silence`: none is open, or with `faults`: the daemon does not keep all
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "SCENE", requires = "screenshot", requires = "fixtures", conflicts_with_all = ["large", "without_project"], value_parser = questions)]
        questions: Option<komrade_hq::hq::fixtures::QuestionsScene>,

        /// With `--fixtures`, what comes of sending the stamps: `refused` by the mail, or `not-read`, as the file of one could not be read. They are sent otherwise
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "OUTCOME", requires = "fixtures", conflicts_with_all = ["large", "without_project"], value_parser = sending)]
        sending: Option<komrade_hq_change::fixtures::SendingScene>,

        /// With `--fixtures`, what comes of putting back a stamp that I took off: `no-files`, which passes, or `refused` for good. It comes back otherwise
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "OUTCOME", requires = "fixtures", conflicts_with_all = ["large", "without_project", "sending"], value_parser = restoring)]
        restoring: Option<komrade_hq_change::fixtures::RestoringScene>,

        /// With `--three-sessions`, pick the one called `codex` to send the stamps to, after the keys, before the window is drawn
        #[cfg(feature = "screenshot")]
        #[arg(long, requires = "screenshot", requires = "three_sessions")]
        send_to_codex: bool,

        /// Open the menu of the first session before the window is drawn
        #[cfg(feature = "screenshot")]
        #[arg(long, requires = "screenshot", requires = "fixtures")]
        session_menu: bool,

        /// Scroll the code this many columns of its font to the right, after the keys, before the window is drawn
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "COLUMNS", requires = "screenshot")]
        sideways: Option<i32>,

        /// Select the code from one row and column to another, as a drag of the mouse would, after the keys:
        /// `3:4..12:10`, or on the old or the new side of two columns `old:3:4..12:10`. `3:0..3:0` is a click, which marks
        /// the line
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "FROM..TO", requires = "screenshot", value_parser = selection)]
        select: Option<(komrade_hq_change::CodePoint, komrade_hq_change::CodePoint)>,

        /// Hold the mouse down at one point of the window and move it to another, after the keys, and draw the window
        /// before it is let go: `600x20..1200x450`
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "FROM..TO", requires = "screenshot", value_parser = drag)]
        drag: Option<komrade_hq::Drag>,

        /// Open the ring of the stamps with the right button at one point of the code, move to another with the button down,
        /// and draw the window before it is let go. It comes after `--select` and the keys: `600x300..660x300`
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "FROM..TO", requires = "screenshot", value_parser = drag)]
        ring: Option<komrade_hq::Drag>,

        /// Leave the ring open at one point of the code with a short press, and point at another
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "FROM..TO", requires = "screenshot", value_parser = drag, conflicts_with = "ring")]
        ring_left_open: Option<komrade_hq::Drag>,

        /// The keys to press before the window is drawn, as gpui writes them: `j`, `/`, `escape`
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "KEY", num_args = 1.., requires = "screenshot", value_parser = key)]
        keys: Vec<gpui::Keystroke>,

        /// The keys to press after `--select`, as the letters of the stamps
        #[cfg(feature = "screenshot")]
        #[arg(long, value_name = "KEY", num_args = 1.., requires = "screenshot", value_parser = key)]
        then_keys: Vec<gpui::Keystroke>,
    }

    #[cfg(feature = "screenshot")]
    fn key(written: &str) -> Result<gpui::Keystroke, String> {
        gpui::Keystroke::parse_with_os(written, gpui::OperatingSystem::Mac)
            .map_err(|_| format!("`{written}` is no key"))
    }

    #[cfg(feature = "screenshot")]
    fn shows(written: &str) -> Result<komrade_hq_change::Shows, String> {
        match written {
            "new" => Ok(komrade_hq_change::Shows::New),
            "all" => Ok(komrade_hq_change::Shows::All),
            _ => Err(format!("`{written}` is neither `new` nor `all`")),
        }
    }

    #[cfg(feature = "screenshot")]
    fn overview(written: &str) -> Result<komrade_hq_change::OverviewLayout, String> {
        match written {
            "over" => Ok(komrade_hq_change::OverviewLayout::OverTheCode),
            "place" => Ok(komrade_hq_change::OverviewLayout::InPlaceOfTheCode),
            _ => Err(format!("`{written}` is neither `over` nor `place`")),
        }
    }

    #[cfg(feature = "screenshot")]
    fn style(written: &str) -> Result<komrade_hq_change::DiffStyle, String> {
        match written {
            "unified" => Ok(komrade_hq_change::DiffStyle::Unified),
            "split" => Ok(komrade_hq_change::DiffStyle::Split),
            _ => Err(format!(
                "`{written}` is no layout, as `unified` and `split` are"
            )),
        }
    }

    #[cfg(feature = "screenshot")]
    fn filter(written: &str) -> Result<komrade_hq_inbox::Filter, String> {
        match written {
            "inbox" => Ok(komrade_hq_inbox::Filter::Inbox),
            "all" => Ok(komrade_hq_inbox::Filter::All),
            _ => Err(format!("`{written}` is no view, as `inbox` and `all` are")),
        }
    }

    #[cfg(feature = "screenshot")]
    fn mail_filter(written: &str) -> Result<komrade_hq_mail::Filter, String> {
        use komrade_hq_mail::Filter;
        match written {
            "unread" => Ok(Filter::Unread),
            "all" => Ok(Filter::All),
            _ => Err(format!(
                "`{written}` is no filter, as `unread` and `all` are"
            )),
        }
    }

    #[cfg(feature = "screenshot")]
    fn adopting(written: &str) -> Result<komrade_hq::hq::fixtures::Adopting, String> {
        use komrade_hq::hq::fixtures::Adopting;
        match written {
            "unanswered" => Ok(Adopting::Unanswered),
            "refused" => Ok(Adopting::Refused),
            _ => Err(format!(
                "`{written}` is no outcome, as `unanswered` and `refused` are"
            )),
        }
    }

    #[cfg(feature = "screenshot")]
    fn ending(written: &str) -> Result<komrade_hq::hq::fixtures::Ending, String> {
        use komrade_hq::hq::fixtures::Ending;
        match written {
            "unanswered" => Ok(Ending::Unanswered),
            "holds-work" => Ok(Ending::HoldsWork),
            "holds-much" => Ok(Ending::HoldsMuch),
            "holds-more" => Ok(Ending::HoldsMore),
            _ => Err(format!(
                "`{written}` is no outcome, as `unanswered`, `holds-work`, `holds-much` and `holds-more` are"
            )),
        }
    }

    #[cfg(feature = "screenshot")]
    fn creating(written: &str) -> Result<komrade_hq::hq::fixtures::Creating, String> {
        use komrade_hq::hq::fixtures::Creating;
        match written {
            "unanswered" => Ok(Creating::Unanswered),
            "text-unanswered" => Ok(Creating::TextUnanswered),
            "session-not-started" => Ok(Creating::SessionNotStarted),
            "agent-not-started" => Ok(Creating::AgentNotStarted),
            _ => Err(format!(
                "`{written}` is no outcome, as `unanswered`, `text-unanswered`, `session-not-started` and `agent-not-started` are"
            )),
        }
    }

    #[cfg(feature = "screenshot")]
    fn terminal(written: &str) -> Result<komrade_hq::hq::fixtures::TerminalScene, String> {
        use komrade_hq::hq::fixtures::TerminalScene;
        use komrade_hq_terminal::fixtures::Fixture;
        match written {
            "agent" => Ok(TerminalScene::Session(Fixture::Agent)),
            "shell" => Ok(TerminalScene::Session(Fixture::Shell)),
            "looks" => Ok(TerminalScene::Session(Fixture::Looks)),
            "selected" => Ok(TerminalScene::Selected),
            "connecting" => Ok(TerminalScene::Connecting),
            "lost" => Ok(TerminalScene::Lost),
            "ended" => Ok(TerminalScene::Ended),
            _ => Err(format!("`{written}` is no terminal, as `agent` is")),
        }
    }

    #[cfg(feature = "screenshot")]
    fn sending(written: &str) -> Result<komrade_hq_change::fixtures::SendingScene, String> {
        use komrade_hq_change::fixtures::SendingScene;
        match written {
            "refused" => Ok(SendingScene::Refused),
            "not-read" => Ok(SendingScene::NotRead),
            _ => Err(format!(
                "`{written}` is no outcome, as `refused` and `not-read` are"
            )),
        }
    }

    #[cfg(feature = "screenshot")]
    fn restoring(written: &str) -> Result<komrade_hq_change::fixtures::RestoringScene, String> {
        use komrade_hq_change::fixtures::RestoringScene;
        match written {
            "no-files" => Ok(RestoringScene::NoFiles),
            "refused" => Ok(RestoringScene::Refused),
            _ => Err(format!(
                "`{written}` is no outcome, as `no-files` and `refused` are"
            )),
        }
    }

    #[cfg(feature = "screenshot")]
    fn questions(written: &str) -> Result<komrade_hq::hq::fixtures::QuestionsScene, String> {
        use komrade_hq::hq::fixtures::QuestionsScene;
        match written {
            "each-kind" => Ok(QuestionsScene::EachKind),
            "silence" => Ok(QuestionsScene::Silence),
            "faults" => Ok(QuestionsScene::Faults),
            _ => Err(format!("`{written}` is no scene, as `silence` is")),
        }
    }

    #[cfg(feature = "screenshot")]
    fn heading(written: &str) -> Result<komrade_hq_inbox::HeadingId, String> {
        let mut names = written.split('/').map(str::to_owned);
        let project = names.next().filter(|project| !project.is_empty());
        let project = project.ok_or_else(|| format!("`{written}` is no heading"))?;
        Ok(komrade_hq_inbox::HeadingId {
            group: format!("project:{project}"),
            path: names.collect(),
        })
    }

    #[cfg(feature = "screenshot")]
    fn selection(
        written: &str,
    ) -> Result<(komrade_hq_change::CodePoint, komrade_hq_change::CodePoint), String> {
        use komrade_hq_change::{CodePoint, Side};
        let no_selection =
            || format!("`{written}` is no selection, as `3:4..12:10` and `old:3:4..12:10` are");
        let (side, points) = match written.split_once(':') {
            Some(("old", points)) => (Side::Old, points),
            Some(("new", points)) => (Side::New, points),
            _ => (Side::Unified, written),
        };
        let point = |written: &str| -> Result<CodePoint, String> {
            let (row, column) = written.split_once(':').ok_or_else(no_selection)?;
            Ok(CodePoint {
                row: row.parse().map_err(|_| no_selection())?,
                side,
                column: column.parse().map_err(|_| no_selection())?,
            })
        };
        let (from, to) = points.split_once("..").ok_or_else(no_selection)?;
        Ok((point(from)?, point(to)?))
    }

    #[cfg(feature = "screenshot")]
    fn drag(written: &str) -> Result<komrade_hq::Drag, String> {
        let (from, to) = written
            .split_once("..")
            .ok_or_else(|| format!("`{written}` is no drag, as `600x20..1200x450` is"))?;
        Ok((size(from)?, size(to)?))
    }

    #[cfg(feature = "screenshot")]
    fn size(written: &str) -> Result<(f32, f32), String> {
        let no_size = || format!("`{written}` is no size, as `900x400` is");
        let (width, height) = written.split_once('x').ok_or_else(no_size)?;
        Ok((
            width.parse().map_err(|_| no_size())?,
            height.parse().map_err(|_| no_size())?,
        ))
    }

    /// The seat of the one window for the daemon on `socket`, or how this process ends because it opens none. Without a
    /// seat the app opens all the same: two windows are better than none.
    fn only_window(
        started: Started,
        socket: &Path,
        dirs: &KomradeDirs,
    ) -> Result<Option<Seat>, ExitCode> {
        let daemon = seat::one_path(socket);
        let files = SeatFiles {
            lock: dirs.hq_lock(&daemon),
            socket: dirs.hq_socket(&daemon),
        };
        let program = std::env::current_exe().unwrap_or_default();
        let mine = seat::build_of(env!("CARGO_PKG_VERSION"), &program);
        let (found, seat) = match seat::take(files, mine.clone(), &SeatConfiguration::default()) {
            Ok(Place::Mine(seat)) => (Found::Nothing, Some(seat)),
            Ok(Place::Taken(found)) => (found, None),
            Err(error) => {
                eprintln!("komrade_hq: {error}");
                (Found::Nothing, None)
            }
        };
        match outcome(started, &found, &mine) {
            Outcome::OpensAWindow => Ok(seat),
            Outcome::NoneIsOpen => Err(ExitCode::from(NONE_IS_OPEN)),
            Outcome::IsInFront(says) => {
                println!("{says}");
                Err(ExitCode::SUCCESS)
            }
            Outcome::DoesNotAnswer(says) => {
                eprintln!("{says}");
                Err(ExitCode::from(DOES_NOT_ANSWER))
            }
        }
    }

    pub fn main() -> ExitCode {
        let args = Args::parse();
        komrade_logging::init();
        let dirs = match KomradeDirs::from_env() {
            Ok(dirs) => dirs,
            Err(error) => {
                eprintln!("komrade_hq: {error}");
                return ExitCode::FAILURE;
            }
        };
        #[cfg(feature = "screenshot")]
        let large = args.large;
        #[cfg(not(feature = "screenshot"))]
        let large = false;
        #[cfg(feature = "screenshot")]
        let without_project = args.without_project;
        #[cfg(not(feature = "screenshot"))]
        let without_project = false;
        let source = match (args.fixtures, args.socket) {
            (true, _) if without_project => Source::FixturesWithoutProject,
            (true, _) if large => Source::LargeFixtures,
            (true, _) => Source::Fixtures,
            (false, Some(socket)) => Source::Daemon(FollowConfiguration::new(socket)),
            (false, None) => Source::Daemon(FollowConfiguration::new(dirs.socket("daemon"))),
        };
        #[cfg(feature = "screenshot")]
        let source = match args.three_sessions {
            true => Source::FixturesOfThreeSessions,
            false => source,
        };
        #[cfg(feature = "screenshot")]
        let source = match args.adopting {
            Some(adopting) => Source::FixturesAdopting(adopting),
            None => source,
        };
        #[cfg(feature = "screenshot")]
        let source = match args.ending {
            Some(ending) => Source::FixturesEnding(ending),
            None => source,
        };
        #[cfg(feature = "screenshot")]
        let source = match args.creating {
            Some(creating) => Source::FixturesCreating(creating),
            None => source,
        };
        #[cfg(feature = "screenshot")]
        let source = match args.terminal {
            Some(scene) => Source::FixturesTerminal(scene),
            None => source,
        };
        #[cfg(feature = "screenshot")]
        let source = match args.questions {
            Some(scene) => Source::FixturesQuestions(scene),
            None => source,
        };
        #[cfg(feature = "screenshot")]
        let source = match args.sending {
            Some(scene) => Source::FixturesSending(scene),
            None => source,
        };
        #[cfg(feature = "screenshot")]
        let source = match args.restoring {
            Some(scene) => Source::FixturesRestoring(scene),
            None => source,
        };
        #[cfg(feature = "screenshot")]
        if let Some(into) = args.screenshot {
            use komrade_hq::hq::Command;
            use komrade_hq_change::ChangeCommand;
            use komrade_hq_inbox::InboxCommand;
            use komrade_hq_shell::{Page, ShellCommand};
            let shown = args
                .inbox
                .map(|filter| Command::Inbox(InboxCommand::Show { filter }));
            let laid_out = args
                .diff
                .map(|style| Command::Change(ChangeCommand::LayOut { style }));
            let changed = args
                .changed
                .map(|shows| Command::Change(ChangeCommand::Show { shows }));
            let options = args
                .display_options
                .then_some(Command::Shell(ShellCommand::Open(Page::DISPLAY_OPTIONS)));
            let factories = args
                .factories
                .then_some(Command::Shell(ShellCommand::ToggleFactories));
            let session_menu = args.session_menu.then(|| {
                Command::Shell(ShellCommand::OpenSessionMenu {
                    session: komrade_hq::hq::fixtures::first_session(),
                    at: komrade_hq_shell::MenuAt::Button,
                })
            });
            let mail = args.mail.into_iter().flat_map(|filter| {
                [
                    Command::Shell(ShellCommand::Show(komrade_hq_shell::Screen::WalkieTalkie)),
                    Command::Mail(komrade_hq_mail::MailCommand::Show { filter }),
                ]
            });
            let questions = args.questions.map(|_| {
                Command::Shell(ShellCommand::GoToOrLeave(
                    komrade_hq_shell::Screen::Questions,
                ))
            });
            let journal = args.journal.then_some(Command::Shell(ShellCommand::Show(
                komrade_hq_shell::Screen::Journal,
            )));
            let collapsed = args
                .collapse
                .map(|heading| Command::Inbox(InboxCommand::ToggleHeading { heading }));
            let commands = shown
                .into_iter()
                .chain(collapsed)
                .chain(laid_out)
                .chain(changed)
                .chain(options)
                .chain(factories)
                .chain(session_menu)
                .chain(mail)
                .chain(questions)
                .chain(journal)
                .collect();
            let selected = args.select.into_iter().flat_map(|(from, to)| {
                [
                    ChangeCommand::Press {
                        at: from,
                        press: komrade_hq_change::Press::Place,
                    },
                    ChangeCommand::Drag { to },
                    ChangeCommand::Release,
                ]
                .map(Command::Change)
            });
            let picked = args.send_to_codex.then(|| {
                let session = Some(komrade_hq::hq::fixtures::codex());
                Command::Change(ChangeCommand::InTheList(
                    komrade_hq_change::ListCommand::SendTo(session),
                ))
            });
            let overview = args.overview.into_iter().flat_map(|layout| {
                [
                    ChangeCommand::LayOutTheOverview { layout },
                    ChangeCommand::ToggleOverview,
                ]
                .map(Command::Change)
            });
            let then = args
                .sideways
                .map(|by| Command::Change(ChangeCommand::Sideways { by }))
                .into_iter()
                .chain(selected)
                .chain(picked)
                .chain(overview)
                .collect();
            let before = komrade_hq::Before {
                commands,
                keys: args.keys,
                then,
                then_keys: args.then_keys,
                drag: args.drag,
                ring: args
                    .ring
                    .map(komrade_hq::RingDrawn::Held)
                    .or(args.ring_left_open.map(komrade_hq::RingDrawn::LeftOpen)),
            };
            return match komrade_hq::draw(source, args.size, before, into) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("komrade_hq: {error:?}");
                    ExitCode::FAILURE
                }
            };
        }
        let kept = KeptIn::Files {
            settings: dirs.hq_settings(),
            recently_opened: dirs.hq_recently_opened(),
            in_front: dirs.hq_in_front(),
        };
        let started = match args.bring_to_front {
            true => Started::Question,
            false => Started::App,
        };
        let seat = match &source {
            Source::Daemon(daemon) => match only_window(started, &daemon.socket, &dirs) {
                Ok(seat) => seat,
                Err(ended) => return ended,
            },
            // What is made up is no window on a daemon: it stands next to one, and next to others like it.
            Source::Fixtures
            | Source::LargeFixtures
            | Source::FixturesWithoutProject
            | Source::FixturesAdopting(_)
            | Source::FixturesEnding(_)
            | Source::FixturesCreating(_)
            | Source::FixturesTerminal(_)
            | Source::FixturesOfThreeSessions
            | Source::FixturesQuestions(_)
            | Source::FixturesSending(_)
            | Source::FixturesRestoring(_) => None,
        };
        match komrade_hq::run(source, kept, seat) {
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
