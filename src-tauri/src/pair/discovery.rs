//! Finding the other device: the client asks the whole network and the host answers.
use super::{is_local, PairError};
use crate::pair::wire::MAGIC;
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::Instant;

#[derive(Debug, Serialize, Deserialize)]
struct Question {
    /// The host looked for; without it, whichever is showing a code.
    host: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Here {
    id: String,
    port: u16,
}

fn packet<T: Serialize>(kind: u8, value: &T) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.push(kind);
    out.extend(serde_json::to_vec(value).unwrap_or_default());
    out
}

fn unpack<'a, T: Deserialize<'a>>(kind: u8, bytes: &'a [u8]) -> Option<T> {
    let rest = bytes.strip_prefix(MAGIC.as_slice())?.strip_prefix(&[kind])?;
    serde_json::from_slice(rest).ok()
}

/// Every network of this computer, as the default one may be a virtual machine's.
fn broadcasts() -> Vec<Ipv4Addr> {
    let mut out = vec![Ipv4Addr::BROADCAST];
    for interface in if_addrs::get_if_addrs().unwrap_or_default() {
        if let if_addrs::IfAddr::V4(v4) = interface.addr {
            let to = if v4.ip.is_loopback() { Some(v4.ip) } else { v4.broadcast };
            out.extend(to.filter(|to| !out.contains(to)));
        }
    }
    out
}

/// Where the hosts are: the one asked for (as soon as it answers), or all those showing a code.
pub async fn find(host: Option<&str>, port: u16, wait: Duration) -> Result<Vec<SocketAddr>, PairError> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    socket.set_broadcast(true)?;
    let question = packet(b'?', &Question { host: host.map(str::to_string) });
    let to = broadcasts();
    let end = Instant::now() + wait;
    let mut found: Vec<(String, SocketAddr)> = Vec::new();
    let mut buffer = [0u8; 512];
    // Asked more than once: a datagram may be lost, above all over wifi.
    while Instant::now() < end {
        for ip in &to {
            let _ = socket.send_to(&question, (*ip, port)).await;
        }
        let again = end.min(Instant::now() + Duration::from_millis(500));
        while let Ok(received) = tokio::time::timeout_at(again, socket.recv_from(&mut buffer)).await {
            // Windows reports here that nobody listened at one of the addresses.
            let Ok((len, from)) = received else {
                tokio::time::sleep(Duration::from_millis(5)).await;
                continue;
            };
            let Some(here) = unpack::<Here>(b'!', &buffer[..len]) else { continue };
            if !is_local(from.ip()) || host.is_some_and(|h| h != here.id) || found.iter().any(|(id, _)| *id == here.id) {
                continue;
            }
            found.push((here.id, SocketAddr::new(from.ip(), here.port)));
            if host.is_some() {
                return Ok(vec![found[0].1]);
            }
        }
    }
    Ok(found.into_iter().map(|(_, address)| address).collect())
}

/// Answers for ever. `shows_code` says whether a code is on screen right now.
pub async fn answer(socket: UdpSocket, id: String, tcp_port: u16, shows_code: impl Fn() -> bool) {
    let here = packet(b'!', &Here { id: id.clone(), port: tcp_port });
    let mut buffer = [0u8; 512];
    loop {
        let Ok((len, from)) = socket.recv_from(&mut buffer).await else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        let Some(question) = unpack::<Question>(b'?', &buffer[..len]) else { continue };
        let for_us = match question.host {
            Some(host) => host == id,
            None => shows_code(),
        };
        if for_us && is_local(from.ip()) {
            let _ = socket.send_to(&here, from).await;
        }
    }
}

/// The address of this computer in its network, to be typed by hand on the other. Nothing is sent.
pub fn own_address() -> Option<Ipv4Addr> {
    let routed = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|s| s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).and_then(|()| s.local_addr()))
        .ok()
        .and_then(|a| match a {
            SocketAddr::V4(a) => Some(*a.ip()),
            SocketAddr::V6(_) => None,
        });
    let usable = |ip: &Ipv4Addr| is_local((*ip).into()) && !ip.is_loopback();
    routed.filter(usable).or_else(|| {
        if_addrs::get_if_addrs().ok()?.into_iter().find_map(|i| match i.addr {
            if_addrs::IfAddr::V4(v4) => Some(v4.ip).filter(usable),
            if_addrs::IfAddr::V6(_) => None,
        })
    })
}
