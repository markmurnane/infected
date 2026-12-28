use bevy::log::LogPlugin;
use server::MatchOptions;
use server::dedicated::{ServerInfo, ServerOptions, build_app};

fn main() {
    let mut options = ServerOptions { port: shared::DEFAULT_PORT, room: None, game: MatchOptions::default() };
    let usage = format!("usage: server [--port 5577] [--room CODE] {}", MatchOptions::USAGE);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next()) {
            ("--port", Some(value)) => match value.parse() {
                Ok(port) => options.port = port,
                Err(_) => exit(&format!("invalid port: {value}\n{usage}")),
            },
            ("--room", Some(value))
                if value.chars().all(|c| c.is_ascii_alphanumeric()) && !value.is_empty() =>
            {
                options.room = Some(value)
            }
            (name, Some(value)) if options.game.set(name.trim_start_matches("--"), &value).is_some() => {}
            _ => exit(&usage),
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
