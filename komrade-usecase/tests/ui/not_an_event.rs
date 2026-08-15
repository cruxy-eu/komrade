use komrade_usecase::command;

// `String` is not an `Event` and `()` is not `std::error::Error`, so the
// generated `Command` impl must fail to compile.
#[command]
async fn bad(cx: &impl komrade_usecase::UseCaseContext) -> Result<String, ()> {
    let _ = cx;
    Ok(String::new())
}

fn main() {}
