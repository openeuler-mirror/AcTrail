fn main() {
    if let Err(error) = run_from_env() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

fn run_from_env() -> Result<(), String> {
    let request = view::parse_invocation(std::env::args().skip(1))?;
    let output = match request {
        view::ViewRequest::Storage(invocation) => view::render_storage_view(invocation)?,
        view::ViewRequest::Fsm(invocation) => view::run_fsm(invocation)?,
    };
    println!("{output}");
    Ok(())
}
