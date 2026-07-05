use komrade_usecase::command;

// `String` is not an `Event` and `()` is not a `FailureEvent`, so the generated
// `Command` impl must fail to compile.
#[command]
async fn bad() -> Result<String, ()> {
    Ok(String::new())
}

fn main() {}
