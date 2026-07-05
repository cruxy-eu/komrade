#[test]
fn command_rejects_non_event_result() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/ui/not_an_event.rs");
}
