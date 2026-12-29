//! How a hook hands the agent of a session its mail.

use komrade_agents::{
    AgentCli, HandedOverText, MailHandedOver, MailMoment, MailMomentOfTurn, MailOfHook,
    MessageThatWaits, RestOfMail, UnreadMail, unread_text,
};
use komrade_walkie_talkie_client::{
    AgentProcess, Delivery, DeliveryPrinted, HandedMail, Moment, Rest, TakeDelivery, Takes, Turn,
    Unread, WalkieTalkieClient, WorkspaceNotKnown,
};

use crate::cmd::radio::to_read;

/// The hook that asks, of the agent itself.
pub struct Hook {
    pub cli: AgentCli,
    pub agent: AgentProcess,
    pub at: MailMomentOfTurn,
    /// When it was started, by the clock of [`now`](komrade_machine::agent_files::now).
    pub order: u64,
}

/// What was printed for the agent.
pub enum Handed {
    Mail(Printed),
    /// That there is mail, and none of it whole.
    Note,
}

/// Mail that was printed for the agent, whole. Without [`say`](Self::say) it stays unread, and comes again.
pub struct Printed {
    agent: AgentProcess,
    taken: u64,
}

impl Printed {
    /// Tells the daemon at `order`. It is the last thing that a hook does: the agent CLI throws away what one that takes
    /// too long has printed, and the next hook would then confirm mail that nobody saw.
    pub async fn say(self, radio: &WalkieTalkieClient, order: u64) {
        let Self { agent, taken } = self;
        let printed = DeliveryPrinted {
            agent,
            taken,
            order,
        };
        // Whether it was heard or not, there is nothing left to do.
        let _ = radio.delivery_printed(&printed).await;
    }
}

impl Hook {
    /// Hands `print` what the agent is to read of its mail. `None` when there is none, or when anything on the way fails.
    pub async fn hand_over(
        self,
        radio: &WalkieTalkieClient,
        print: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> Option<Handed> {
        let Self {
            cli,
            agent,
            at,
            order,
        } = self;
        let take = TakeDelivery {
            agent: agent.clone(),
            turn: Turn {
                conversation: at.conversation.as_str().to_owned(),
                prompt: at.prompt,
            },
            moment: match at.moment {
                MailMoment::Prompt => Moment::Prompt,
                MailMoment::ToolBoundary => Moment::ToolBoundary,
                MailMoment::TurnEnd => Moment::TurnEnd,
            },
            takes: match at.does {
                MailOfHook::HandOver => Takes::Mail,
                MailOfHook::Confirm => Takes::Nothing,
            },
            order,
            characters: cli.mail_characters(),
        };
        let delivery = radio.take_delivery(&take).await.ok()?.ok()?;
        if take.takes == Takes::Nothing {
            return None;
        }
        let (text, handed) = match delivery {
            Delivery::Unread(Unread { address, messages }) => {
                let named = messages.iter().map(|it| MessageThatWaits {
                    id: it.id.to_string(),
                    from: it.from.to_string(),
                });
                let text = unread_text(&UnreadMail {
                    address: address.to_string(),
                    messages: named.collect(),
                });
                (text, Handed::Note)
            }
            Delivery::Mail(mail) => match cli.handed_over_text(&handed_over(&mail)) {
                HandedOverText::Nothing => return None,
                HandedOverText::TooLong(text) => (text, Handed::Note),
                HandedOverText::Whole(text) if mail.messages.is_empty() => (text, Handed::Note),
                HandedOverText::Whole(text) => {
                    let printed = Printed {
                        agent,
                        taken: order,
                    };
                    (text, Handed::Mail(printed))
                }
            },
        };
        print(&cli.hook_answer(at.moment, &text)?).ok()?;
        Some(handed)
    }
}

fn handed_over(delivery: &HandedMail) -> MailHandedOver<'_> {
    let named = |ids: &[_]| ids.iter().map(ToString::to_string).collect();
    MailHandedOver {
        address: delivery.address.to_string(),
        messages: to_read(&delivery.messages, &delivery.closed),
        given_before: named(&delivery.given_before),
        unreadable: named(&delivery.unreadable),
        rest: match delivery.rest {
            None => RestOfMail::Nothing,
            Some(Rest::ComesNext { messages }) => RestOfMail::ComesNext { messages },
            Some(Rest::WaitsForACheck { messages }) => RestOfMail::WaitsForACheck { messages },
        },
        workspace_not_known: (delivery.workspace_not_known.as_ref())
            .map(|WorkspaceNotKnown { reason }| reason.clone()),
    }
}

#[cfg(test)]
pub mod tests {
    use komrade_agents::ConversationId;
    use komrade_sessions_client::{Place, Token};
    use komrade_walkie_talkie_client::{
        DeliveryError, Kind, MailText, Message, Timestamp, UnreadMessage, Writer,
    };

    use super::*;
    use crate::local_daemon::ControlPlane;
    use crate::local_daemon::fake::{Answers, FakeDaemon, Mail, TOKEN_OF_THE_SESSION, session_in};
    use crate::local_daemon::tests::soon;

    const TAKEN: &str = r#"login@kp/main: {"agent":{"run":"one","process":31},"turn":{"conversation":"7c41e0b2","prompt":"550e8400"},"moment":"tool-boundary","takes":"mail","order":9,"characters":7100}"#;
    const PRINTED: &str =
        r#"login@kp/main: {"agent":{"run":"one","process":31},"taken":9,"order":12}"#;

    pub fn delivery(body: &str) -> Delivery {
        Delivery::Mail(HandedMail {
            messages: vec![Message {
                id: "msg-7f3a9c-813".parse().unwrap(),
                safehouse: "sh-7f3a9c-813".parse().unwrap(),
                kind: Kind::Note,
                from: "claude@kp/api".parse().unwrap(),
                written_by: Writer::Agent,
                to: "login@kp/main".parse().unwrap(),
                in_reply_to: None,
                instead_of: None,
                asked_by: None,
                subject: Some(MailText::new("The port is 8443 now")),
                body: MailText::new(body),
                asks: None,
                sent_at: Timestamp::UNIX_EPOCH,
                cut: None,
            }],
            ..nothing()
        })
    }

    /// What an agent is told as its turn ends while a message waits.
    pub fn one_waits() -> Delivery {
        Delivery::Unread(Unread {
            address: "login@kp/main".parse().unwrap(),
            messages: vec![UnreadMessage {
                id: "msg-7f3a9c-813".parse().unwrap(),
                from: "claude@kp/api".parse().unwrap(),
            }],
        })
    }

    pub fn nothing() -> HandedMail {
        HandedMail {
            address: "login@kp/main".parse().unwrap(),
            messages: vec![],
            closed: vec![],
            given_before: vec![],
            unreadable: vec![],
            rest: None,
            workspace_not_known: None,
        }
    }

    /// What a hook at `moment` that `does` this prints when the daemon answers `delivered`, and what it asked the daemon.
    async fn handed(
        (moment, does): (MailMoment, MailOfHook),
        delivered: Result<Delivery, DeliveryError>,
        prints: fn(&str) -> std::io::Result<()>,
    ) -> (Option<String>, Vec<String>) {
        let daemon = FakeDaemon::with(Answers {
            session: session_in(Place::Workspace {
                workspace: "kp/main".parse().unwrap(),
            }),
            mail: Some(Mail {
                delivered,
                ..Mail::default()
            }),
            ..Answers::default()
        });
        let hook = Hook {
            cli: AgentCli::Claude,
            agent: AgentProcess {
                run: "one".to_owned(),
                process: 31,
            },
            at: MailMomentOfTurn {
                moment,
                does,
                conversation: ConversationId::new("7c41e0b2").unwrap(),
                prompt: "550e8400".to_owned(),
            },
            order: 9,
        };
        let mut printed = None;
        let print = |text: &str| {
            printed = Some(text.to_owned());
            prints(text)
        };
        let token = Token::new(TOKEN_OF_THE_SESSION).unwrap();
        let plane = ControlPlane::showing(daemon.socket(), token).unwrap();
        let radio = plane.walkie_talkie();
        if let Some(Handed::Mail(whole)) = soon(hook.hand_over(&radio, print)).await {
            soon(whole.say(&radio, 12)).await;
        }
        (printed, daemon.asked())
    }

    const AT_A_PROMPT: (MailMoment, MailOfHook) = (MailMoment::Prompt, MailOfHook::HandOver);
    const AFTER_TOOLS: (MailMoment, MailOfHook) = (MailMoment::ToolBoundary, MailOfHook::HandOver);

    #[tokio::test]
    async fn as_a_turn_ends_one_line_says_that_mail_waits_unless_the_hook_only_confirms() {
        let ends = |does, mail| handed((MailMoment::TurnEnd, does), Ok(mail), |_| Ok(()));

        let (printed, asked) = ends(MailOfHook::HandOver, one_waits()).await;
        let printed: serde_json::Value = serde_json::from_str(&printed.unwrap()).unwrap();
        let said = &printed["hookSpecificOutput"];
        assert_eq!(said["hookEventName"], "Stop");
        assert_eq!(
            said["additionalContext"],
            "From komrade: 1 message for login@kp/main that you have not seen yet: msg-7f3a9c-813 from claude@kp/api. \
             `komrade radio check` prints it."
        );
        assert_eq!(asked.len(), 1, "nothing was handed over: {asked:?}");

        let (printed, asked) = ends(MailOfHook::HandOver, Delivery::Mail(nothing())).await;
        assert_eq!((printed, asked.len()), (None, 1));

        let (printed, asked) = ends(MailOfHook::Confirm, Delivery::Mail(nothing())).await;
        assert_eq!((printed, asked.len()), (None, 1));
        assert!(asked[0].contains(r#""takes":"nothing""#), "{asked:?}");
    }

    #[tokio::test]
    async fn mail_is_printed_for_the_agent_and_then_said_to_be() {
        let (printed, asked) = handed(AFTER_TOOLS, Ok(delivery("Since noon.")), |_| Ok(())).await;

        let printed = printed.unwrap();
        assert!(
            printed.starts_with(r#"{"hookSpecificOutput":"#),
            "{printed}"
        );
        assert!(printed.contains(r"\n> Since noon."), "{printed}");
        assert_eq!(asked, [TAKEN, PRINTED]);
    }

    #[tokio::test]
    async fn an_agent_without_mail_and_one_that_is_refused_get_nothing_to_read() {
        let (printed, asked) = handed(AFTER_TOOLS, Ok(Delivery::Mail(nothing())), |_| Ok(())).await;
        assert_eq!((printed, asked.len()), (None, 1));

        let refused = Err(DeliveryError::NotItsAgent);
        let (printed, asked) = handed(AFTER_TOOLS, refused, |_| Ok(())).await;
        assert_eq!((printed, asked.len()), (None, 1));
    }

    #[tokio::test]
    async fn mail_that_the_agent_did_not_get_whole_is_not_said_to_be_printed() {
        let failed = |_: &str| Err(std::io::ErrorKind::BrokenPipe.into());
        let (_, asked) = handed(AT_A_PROMPT, Ok(delivery("Hi")), failed).await;
        assert_eq!(asked.len(), 1);

        let long = "x".repeat(9_000);
        let (printed, asked) = handed(AT_A_PROMPT, Ok(delivery(&long)), |_| Ok(())).await;
        assert!(printed.unwrap().contains("komrade radio check"));
        assert_eq!(asked.len(), 1);
    }
}
