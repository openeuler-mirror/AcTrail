fn main() {
    if let Err(error) = run_from_env() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

fn run_from_env() -> Result<(), String> {
    let config = match web::parse_args(std::env::args().skip(1)) {
        Ok(config) => config,
        Err(web::WebArgsError::Arguments(error)) => error.exit(),
        Err(error) => return Err(error.to_string()),
    };
    let listen_addr = config.listen_addr;
    web::run_server(config).map_err(|error| format!(
        "run Web server at {listen_addr} failed: {error}; check configuration and storage permissions; stop the process using this address or choose another --addr/--port"
    ))
}
