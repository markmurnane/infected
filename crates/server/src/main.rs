use bevy::log::LogPlugin;
use server::dedicated::{ServerInfo, ServerOptions, build_app};

const USAGE: &str = "usage: server [--port 5577] [--room CODE] [--zombies N]";

fn main() {
    let mut options = ServerOptions { port: shared::DEFAULT_PORT, room: None, max_zombies: None };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next()) {
            ("--port", Some(value)) => match value.parse() {
                Ok(port) => options.port = port,
                Err(_) => exit(&format!("invalid port: {value}\n{USAGE}")),
            },
            ("--zombies", Some(value)) => match value.parse() {
                Ok(max) => options.max_zombies = Some(max),
                Err(_) => exit(&format!("invalid number of zombies: {value}\n{USAGE}")),
            },
            ("--room", Some(value))
                if value.chars().all(|c| c.is_ascii_alphanumeric()) && !value.is_empty() =>
            {
                options.room = Some(value)
            }
            _ => exit(USAGE),
        }
    }
    let port = options.port;
    let mut app =
        build_app(options).unwrap_or_else(|e| exit(&format!("could not listen on port {port}: {e}")));
    app.add_plugins(LogPlugin::default());

    let ServerInfo { port, room } = app.world().resource::<ServerInfo>().clone();
    println!("\n  Room code:  {room}");
    println!("  Address:    127.0.0.1:{port}");
    println!("  Browser:    http://localhost:8080/?server=127.0.0.1:{port}&room={room}\n");
    app.run();
}

fn exit(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(2)
}
