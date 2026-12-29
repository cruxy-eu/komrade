//! How a hook hands the agent of a session its mail.

use komrade_agents::{
    AgentCli, HandedOverText, MailHandedOver, MailMoment, MailMomentOfTurn, MailOfHook, RestOfMail,
};
use komrade_walkie_talkie_client::{
    AgentProcess, Delivery, DeliveryPrinted, Moment, Rest, TakeDelivery, Takes, Turn,
    WalkieTalkieClient, WorkspaceNotKnown,
};

use crate::cmd::radio::to_read;

/// The hook that asks, of the agent itself.
pub struct Hook {
    pub cli: AgentCli,
    pub agent: AgentProcess,
    pub at: MailMomentOfTurn,
    pub may: MailOfHook,
    /// When it was started, by the clock of [`now`](komrade_machine::agent_files::now).
    pub order: u64,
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
    ) -> Option<Printed> {
        let Self {
            cli,
            agent,
            at,
            may,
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
            takes: match may {
                MailOfHook::HandOver => Takes::Mail,
                MailOfHook::Confirm => Takes::Nothing,
            },
            order,
            characters: cli.mail_characters(),
        };
        let delivery = radio.take_delivery(&take).await.ok()?.ok()?;
        let answer = |text: &str| cli.hook_answer(at.moment, text);
        match cli.handed_over_text(&handed_over(&delivery)) {
            HandedOverText::Nothing => None,
            HandedOverText::TooLong(text) => {
                print(&answer(&text)?).ok()?;
                None
            }
            HandedOverText::Whole(text) => {
                print(&answer(&text)?).ok()?;
                let printed = Printed {
                    agent,
                    taken: order,
                };
                (!delivery.messages.is_empty()).then_some(printed)
            }
        }
    }
}

fn handed_over(delivery: &Delivery) -> MailHandedOver<'_> {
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
mod tests {
    use komrade_agents::ConversationId;
    use komrade_sessions_client::{Place, Token};
    use komrade_walkie_talkie_client::{DeliveryError, Kind, MailText, Message, Timestamp, Writer};

    use super::*;
    use crate::local_daemon::ControlPlane;
    use crate::local_daemon::fake::{Answers, FakeDaemon, Mail, TOKEN_OF_THE_SESSION, session_in};
    use crate::local_daemon::tests::soon;

    const TAKEN: &str = r#"login@kp/main: {"agent":{"run":"one","process":31},"turn":{"conversation":"7c41e0b2","prompt":"550e8400"},"moment":"tool-boundary","takes":"mail","order":9,"characters":7100}"#;
    const PRINTED: &str =
        r#"login@kp/main: {"agent":{"run":"one","process":31},"taken":9,"order":12}"#;

    fn delivery(body: &str) -> Delivery {
        Delivery {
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
        }
    }

    fn nothing() -> Delivery {
        Delivery {
            address: "login@kp/main".parse().unwrap(),
            messages: vec![],
            closed: vec![],
            given_before: vec![],
            unreadable: vec![],
            rest: None,
            workspace_not_known: None,
        }
    }

    /// What a hook at `moment` prints when the daemon answers `delivered`, and what it asked the daemon.
    async fn handed(
        moment: MailMoment,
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
                conversation: ConversationId::new("7c41e0b2").unwrap(),
                prompt: "550e8400".to_owned(),
            },
            may: match moment {
                MailMoment::Prompt | MailMoment::ToolBoundary => MailOfHook::HandOver,
                MailMoment::TurnEnd => MailOfHook::Confirm,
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
        if let Some(whole) = soon(hook.hand_over(&radio, print)).await {
            soon(whole.say(&radio, 12)).await;
        }
        (printed, daemon.asked())
    }

    #[tokio::test]
    async fn mail_is_printed_for_the_agent_and_then_said_to_be() {
        let (printed, asked) = handed(
            MailMoment::ToolBoundary,
            Ok(delivery("Since noon.")),
            |_| Ok(()),
        )
        .await;

        let printed = printed.unwrap();
        assert!(
            printed.starts_with(r#"{"hookSpecificOutput":"#),
            "{printed}"
        );
        assert!(printed.contains(r"\n> Since noon."), "{printed}");
        assert_eq!(asked, [TAKEN, PRINTED]);
    }

    #[tokio::test]
    async fn an_agent_without_mail_and_one_that_ends_its_turn_get_nothing_to_read() {
        let (printed, asked) = handed(MailMoment::ToolBoundary, Ok(nothing()), |_| Ok(())).await;
        assert_eq!((printed, asked.len()), (None, 1));

        let refused = Err(DeliveryError::NotItsAgent);
        let (printed, asked) = handed(MailMoment::ToolBoundary, refused, |_| Ok(())).await;
        assert_eq!((printed, asked.len()), (None, 1));

        let (printed, asked) = handed(MailMoment::TurnEnd, Ok(delivery("Hi")), |_| Ok(())).await;
        assert_eq!((printed, asked.len()), (None, 1));
    }

    #[tokio::test]
    async fn mail_that_the_agent_did_not_get_whole_is_not_said_to_be_printed() {
        let failed = |_: &str| Err(std::io::ErrorKind::BrokenPipe.into());
        let (_, asked) = handed(MailMoment::Prompt, Ok(delivery("Hi")), failed).await;
        assert_eq!(asked.len(), 1);

        let long = "x".repeat(9_000);
        let (printed, asked) = handed(MailMoment::Prompt, Ok(delivery(&long)), |_| Ok(())).await;
        assert!(printed.unwrap().contains("komrade radio check"));
        assert_eq!(asked.len(), 1);
    }
}
