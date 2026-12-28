//! `GET /join?room=CODE` returns a [`JoinTicket`] if the code is right.
//!
//! Deliberately tiny: one route, one short request, no keep-alive.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use core::time::Duration;
use lightyear::netcode::{ConnectToken, Key};
use shared::join::{JoinTicket, normalize_room, to_hex};
use shared::protocol::PROTOCOL_ID;
use shared::{CONNECTION_TIMEOUT_SECS, MAX_PLAYERS};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

pub struct JoinDesk {
    pub room: String,
    pub cert_digest: String,
    pub private_key: Key,
    pub players: Arc<AtomicUsize>,
}

/// Seconds a ticket can be used for after it is issued.
const TICKET_LIFETIME_SECS: i32 = 30;
const MAX_REQUEST: usize = 8 * 1024;
/// Handler threads allowed at once; extra connections are dropped.
const MAX_CONNECTIONS: usize = 32;

static NEXT_CLIENT: AtomicU64 = AtomicU64::new(1);

impl JoinDesk {
    /// Returns an HTTP status line and body.
    fn answer(&self, method: &str, path: &str) -> (&'static str, String) {
        if method == "OPTIONS" {
            return ("204 No Content", String::new());
        }
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        if method != "GET" || route != "/join" {
            return ("404 Not Found", "Not found".into());
        }
        let room = query.split('&').find_map(|pair| pair.strip_prefix("room=")).unwrap_or("");
        if normalize_room(room) != self.room {
            return ("403 Forbidden", "Wrong room code".into());
        }
        if self.players.load(Ordering::Relaxed) >= MAX_PLAYERS {
            return ("409 Conflict", "This match is full".into());
        }
        match self.ticket() {
            Some(body) => ("200 OK", body),
            None => ("500 Internal Server Error", "Could not create a ticket".into()),
        }
    }

    fn ticket(&self) -> Option<String> {
        let id = NEXT_CLIENT.fetch_add(1, Ordering::Relaxed);
        // The address inside the token is unused (see `server_addr_check`).
        let token = ConnectToken::build("127.0.0.1:1", PROTOCOL_ID, id, self.private_key)
            .timeout_seconds(CONNECTION_TIMEOUT_SECS)
            .expire_seconds(TICKET_LIFETIME_SECS)
            .generate()
            .ok()?;
        let token = to_hex(&token.try_into_bytes().ok()?);
        serde_json::to_string(&JoinTicket { cert_digest: self.cert_digest.clone(), token }).ok()
    }
}

pub fn serve_joins(listener: TcpListener, desk: JoinDesk) {
    let desk = Arc::new(desk);
    let active = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if active.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                continue;
            }
            // Browsers open spare connections and leave them silent, so each
            // gets its own thread rather than blocking the next request.
            active.fetch_add(1, Ordering::Relaxed);
            let (desk, active) = (desk.clone(), active.clone());
            std::thread::spawn(move || {
                let _ = handle(stream, &desk);
                active.fetch_sub(1, Ordering::Relaxed);
            });
        }
    });
}

fn handle(mut stream: TcpStream, desk: &JoinDesk) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut request = Vec::new();
    let mut chunk = [0; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        let read = stream.read(&mut chunk)?;
        if read == 0 || request.len() > MAX_REQUEST {
            return Ok(());
        }
        request.extend_from_slice(&chunk[..read]);
    }
    let request = String::from_utf8_lossy(&request);
    let mut line = request.lines().next().unwrap_or("").split(' ');
    let (status, body) = desk.answer(line.next().unwrap_or(""), line.next().unwrap_or(""));
    write!(
        stream,
        // The page is served by Trunk from another port, so CORS must allow it.
        // The room code is what protects this route.
        "HTTP/1.1 {status}\r\nAccess-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Private-Network: true\r\nCache-Control: no-store\r\n\
         Content-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desk(players: usize) -> JoinDesk {
        JoinDesk {
            room: "ABCD".into(),
            cert_digest: "00".into(),
            private_key: [7; 32],
            players: Arc::new(AtomicUsize::new(players)),
        }
    }

    #[test]
    fn right_code_gets_a_ticket() {
        let (status, body) = desk(0).answer("GET", "/join?room=abcd");
        assert_eq!(status, "200 OK");
        let ticket: JoinTicket = serde_json::from_str(&body).unwrap();
        let token = shared::join::from_hex(&ticket.token).unwrap();
        assert!(ConnectToken::try_from_bytes(&token).is_ok());
    }

    #[test]
    fn wrong_or_missing_code_is_refused() {
        assert_eq!(desk(0).answer("GET", "/join?room=NOPE").0, "403 Forbidden");
        assert_eq!(desk(0).answer("GET", "/join").0, "403 Forbidden");
        assert_eq!(desk(0).answer("GET", "/").0, "404 Not Found");
    }

    #[test]
    fn full_match_is_refused() {
        assert_eq!(desk(MAX_PLAYERS).answer("GET", "/join?room=ABCD").0, "409 Conflict");
    }
}
