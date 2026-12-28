//! Native join request. In the browser the page does this with `fetch`.
#![cfg(not(target_family = "wasm"))]

use core::time::Duration;
use shared::join::{JoinTicket, normalize_room};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};

const TIMEOUT: Duration = Duration::from_secs(5);

pub fn request_ticket(server: &str, room: &str) -> Result<JoinTicket, String> {
    let room = normalize_room(room);
    if !room.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Room codes only contain letters and digits".into());
    }
    let address = server
        .to_socket_addrs()
        .ok()
        .and_then(|mut all| all.find(|a| a.is_ipv4()))
        .ok_or_else(|| format!("Invalid server address: {server}"))?;
    let response = (|| {
        let mut stream = TcpStream::connect_timeout(&address, TIMEOUT)?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        write!(stream, "GET /join?room={room} HTTP/1.1\r\nHost: {server}\r\nConnection: close\r\n\r\n")?;
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        std::io::Result::Ok(response)
    })()
    .map_err(|e| format!("Could not reach {server}: {e}"))?;

    let (head, body) = response.split_once("\r\n\r\n").ok_or("Invalid response from the server")?;
    if head.split(' ').nth(1) != Some("200") {
        return Err(body.to_owned());
    }
    serde_json::from_str(body).map_err(|e| format!("Invalid ticket: {e}"))
}
