//! What every [`Seat`] does.

use komrade_session::{Seat, SeatError, SeatName, Show, TerminalName};

/// A seat to check, made anew for each part of the check.
pub trait SeatUnderTest {
    type Seat: Seat;

    /// I sit at one seat, which shows the terminal `notes`. The terminal `main` runs too, and is shown nowhere.
    fn new() -> impl Future<Output = Self>;

    fn seat(&self) -> &Self::Seat;

    /// What the seat is called that I sit at.
    fn mine(&self) -> SeatName;

    /// The terminal that it shows now.
    fn shows(&self) -> TerminalName;
}

/// Runs every part of the check, each with a seat of its own, and panics at the first that fails.
pub async fn check_seat<T: SeatUnderTest>() {
    a_terminal_is_shown_at_a_seat_that_is_there_and_at_no_other::<T>().await;
}

async fn a_terminal_is_shown_at_a_seat_that_is_there_and_at_no_other<T: SeatUnderTest>() {
    let under_test = T::new().await;
    let (notes, main) = (TerminalName::new("notes"), TerminalName::new("main"));
    let at = |seat| Show::At { seat };

    let nowhere = at(SeatName::new("nobody-sits-here"));
    let refused = under_test.seat().show(&main, nowhere).await;
    assert!(
        matches!(refused, Err(SeatError::Failed { .. })),
        "a seat that is not there shows nothing: {refused:?}"
    );
    assert_eq!(under_test.shows(), notes, "my seat stays as it is");

    let shown = under_test.seat().show(&main, at(under_test.mine())).await;
    assert_eq!(shown, Ok(()), "a seat that is there is found by its name");
    assert_eq!(under_test.shows(), main, "it shows what it was told to");
}
