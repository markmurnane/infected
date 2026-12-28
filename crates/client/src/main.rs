/// In the browser the page starts the game through the functions exported by
/// `client::web`. Naming them here keeps the linker from dropping the library,
/// which would leave a page that loads and does nothing.
#[cfg(target_family = "wasm")]
fn main() {
    std::hint::black_box((
        client::web::start_solo as fn(_, _),
        client::web::start_online as fn(_, _, _, _) -> _,
    ));
}

#[cfg(not(target_family = "wasm"))]
fn main() {
    use client::DevOptions;
    use client::net::GameMode;

    const USAGE: &str = "usage: infected --solo [--zombies N] [--round N] [--points N]\n       infected --server 127.0.0.1:5577 --room CODE [--lag MS]\n       [--bot] works with both";
    let (mut solo, mut server, mut room) = (false, None, None);
    let mut dev = DevOptions::default();
    let mut args = std::env::args().skip(1);
    let fail = |message: &str| -> ! {
        eprintln!("{message}");
        std::process::exit(2)
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--solo" => solo = true,
            "--bot" => dev.bot = true,
            "--server" => server = args.next(),
            "--room" => room = args.next(),
            "--lag" => match args.next().and_then(|ms| ms.parse().ok()) {
                Some(ms) => dev.lag_ms = ms,
                None => fail(USAGE),
            },
            name => {
                let value = args.next().unwrap_or_default();
                if dev.game.set(name.trim_start_matches("--"), &value).is_none() {
                    fail(USAGE);
                }
            }
        }
    }
    let mode = match (solo, server, room) {
        (true, None, None) => GameMode::Solo,
        (false, Some(server), Some(room)) => match client::join::request_ticket(&server, &room) {
            Ok(ticket) => GameMode::Online { server, ticket },
            Err(message) => fail(&message),
        },
        _ => fail(USAGE),
    };
    #[cfg(target_os = "linux")]
    ignore_missing_wayland_socket();
    client::run(mode, dev);
}

/// WSL often sets `WAYLAND_DISPLAY` without a socket behind it, and winit then
/// aborts instead of trying X11.
#[cfg(target_os = "linux")]
fn ignore_missing_wayland_socket() {
    use std::{env, path::PathBuf};
    let (Some(display), Some(dir)) = (env::var_os("WAYLAND_DISPLAY"), env::var_os("XDG_RUNTIME_DIR")) else {
        return;
    };
    if !PathBuf::from(dir).join(display).exists() {
        // SAFETY: called from main before any other thread has started.
        unsafe { env::remove_var("WAYLAND_DISPLAY") };
    }
}
