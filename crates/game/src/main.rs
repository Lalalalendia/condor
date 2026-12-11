mod day;
mod debrief;
mod http;
mod option_round;
mod round;
mod scenario;

use std::process::ExitCode;

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let port = match args.as_slice() {
        [] => 8765,
        [flag, port] if flag == "--port" => port.parse()?,
        _ => return Err("Usage: condor-game [--port PORT]".into()),
    };
    let server = tiny_http::Server::http((std::net::Ipv4Addr::LOCALHOST, port))?;
    let address = server
        .server_addr()
        .to_ip()
        .ok_or("Expected a TCP listener")?;
    println!("http://{address}");
    http::serve(&server, address);
    Ok(())
}
