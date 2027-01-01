//! Finds matches in the same network, and tells by which addresses others reach this machine.

use super::PORT;
use super::lobby::Room;
use crate::sim::record;
use serde::{Deserialize, Serialize};
use std::io::{self, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// What somebody calls who looks for a match.
const CALL: &[u8] = b"lso_bevy: who is there?";
/// Between two calls, and how long a match is shown that does not answer any more.
const EVERY: Duration = Duration::from_secs(1);
const FORGET: Duration = Duration::from_secs(4);
/// Calls that are answered at a time.
const AT_ONCE: usize = 32;

/// What a host says of his match.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct Answer {
    program: u64,
    /// Another number for each match, as one host may answer from several addresses.
    id: u64,
    host: String,
    map: String,
    people: (usize, usize),
    port: u16,
}

/// Answers the calls.
pub struct Beacon {
    socket: UdpSocket,
    port: u16,
    id: u64,
}

impl Beacon {
    /// Calls come to the port of the match itself, or a guest would not know where to call.
    pub fn new(at: Ipv4Addr, port: u16) -> io::Result<Self> {
        let socket = UdpSocket::bind((at, port))?;
        socket.set_nonblocking(true)?;
        let id = u64::from(std::process::id()) << 32 ^ now() as u64;
        Ok(Self { socket, port, id })
    }

    pub fn answer(&mut self, room: &Room) {
        let mut call = [0; 64];
        for _ in 0..AT_ONCE {
            let from = match self.socket.recv_from(&mut call) {
                Ok((count, from)) if call[..count] == *CALL => from,
                Err(error) if error.kind() == ErrorKind::WouldBlock => return,
                // Windows tells here that an older answer has not arrived.
                _ => continue,
            };
            // Nobody outside the network is answered, whatever address he writes on his call.
            if !is_near(from.ip()) {
                continue;
            }
            let map = &room.setup.map;
            let size = map.kilometres();
            let answer = Answer {
                program: record::program(),
                id: self.id,
                host: room.people[0].name.clone(),
                map: format!("{}, {} x {} km", map.map().name, size.x, size.y),
                people: room.count(),
                port: self.port,
            };
            if let Ok(answer) = ron::to_string(&answer) {
                self.socket.send_to(answer.as_bytes(), from).ok();
            }
        }
    }
}

/// A number that is never the same again.
fn now() -> u128 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_nanos()
}

fn is_near(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        IpAddr::V6(_) => false,
    }
}

/// A match that somebody has found.
#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub at: SocketAddr,
    pub host: String,
    pub map: String,
    pub people: (usize, usize),
    /// The host has the same build of the game.
    pub fits: bool,
    id: u64,
}

/// Looks for matches.
pub struct Search {
    /// The addresses of this machine.
    pub addresses: Vec<Ipv4Addr>,
    /// One for each network this machine is in, as a call only goes to one of them.
    sockets: Vec<UdpSocket>,
    port: u16,
    called: Option<Instant>,
    found: Vec<(Found, Instant)>,
}

impl Default for Search {
    fn default() -> Self {
        Self::at(PORT)
    }
}

impl Search {
    /// For hosts that use this port. May take a while.
    pub fn at(port: u16) -> Self {
        let addresses = addresses();
        let mut all = addresses.clone();
        // For a host on the same machine.
        all.push(Ipv4Addr::LOCALHOST);
        let open = |ip: Ipv4Addr| {
            let socket = UdpSocket::bind((ip, 0)).ok()?;
            socket.set_nonblocking(true).ok()?;
            socket.set_broadcast(true).ok()?;
            Some(socket)
        };
        Self {
            addresses,
            sockets: all.into_iter().filter_map(open).collect(),
            port,
            called: None,
            found: Vec::new(),
        }
    }

    /// Calls now and then, and listens. Returns whether the list is another one now.
    pub fn tick(&mut self) -> bool {
        if self.called.is_none_or(|c| c.elapsed() > EVERY) {
            self.called = Some(Instant::now());
            for socket in &self.sockets {
                let here = socket.local_addr().is_ok_and(|a| a.ip().is_loopback());
                let to = if here {
                    Ipv4Addr::LOCALHOST
                } else {
                    Ipv4Addr::BROADCAST
                };
                socket.send_to(CALL, (to, self.port)).ok();
            }
        }
        let old = self.list();
        let mut text = [0; 1024];
        for socket in &self.sockets {
            for _ in 0..AT_ONCE {
                let (count, from) = match socket.recv_from(&mut text) {
                    Ok(all) => all,
                    Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                    Err(_) => continue,
                };
                let answer = std::str::from_utf8(&text[..count]).ok();
                let Some(answer) = answer.and_then(|a| ron::from_str::<Answer>(a).ok()) else {
                    continue;
                };
                let found = Found {
                    at: (from.ip(), answer.port).into(),
                    host: super::lobby::tidy(&answer.host),
                    map: answer
                        .map
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(40)
                        .collect(),
                    people: answer.people,
                    fits: answer.program == record::program(),
                    id: answer.id,
                };
                // One of his addresses is enough, as long as it answers.
                let other = |f: &(Found, Instant)| {
                    f.0.id == found.id && f.0.at != found.at && f.1.elapsed() < 2 * EVERY
                };
                if self.found.iter().any(other) {
                    continue;
                }
                let old = |f: &(Found, Instant)| f.0.id == found.id || f.0.at == found.at;
                self.found.retain(|f| !old(f));
                self.found.push((found, Instant::now()));
            }
        }
        self.found.retain(|f| f.1.elapsed() < FORGET);
        self.found.sort_by_key(|f| f.0.at);
        self.list() != old
    }

    pub fn list(&self) -> Vec<Found> {
        self.found.iter().map(|f| f.0.clone()).collect()
    }
}

/// The addresses of this machine in its networks, the most likely one first. Nothing is sent to find them out.
pub fn addresses() -> Vec<Ipv4Addr> {
    let mut all = Vec::new();
    let mut add = |ip: IpAddr| {
        if let IpAddr::V4(ip) = ip
            && !ip.is_loopback()
            && !ip.is_unspecified()
            && !all.contains(&ip)
        {
            all.push(ip);
        }
    };
    // The way that everything goes which is not for a network of its own.
    let usual = UdpSocket::bind("0.0.0.0:0").and_then(|socket| {
        socket.connect("192.0.2.1:9")?;
        socket.local_addr()
    });
    usual.into_iter().for_each(|a| add(a.ip()));
    let name = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME"));
    if let Ok(name) = name
        && let Ok(others) = (name.as_str(), 0).to_socket_addrs()
    {
        others.for_each(|a| add(a.ip()));
    }
    all
}

/// Public servers that tell by which address a question has come to them (STUN, RFC 5389).
const MIRRORS: [&str; 2] = ["stun.cloudflare.com:3478", "stun.l.google.com:19302"];
const COOKIE: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];

/// The address of this network in the internet, which only somebody outside can tell. Waits for the answer, and asks
/// only when somebody wants to know.
pub fn internet_address() -> Result<Ipv4Addr, String> {
    let all = MIRRORS.iter().find_map(|mirror| ask(mirror).ok());
    all.ok_or_else(|| "Nobody in the internet has answered".into())
}

fn ask(mirror: &str) -> io::Result<Ipv4Addr> {
    let to = mirror.to_socket_addrs()?.find(SocketAddr::is_ipv4);
    let to = to.ok_or(ErrorKind::NotFound)?;
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket.connect(to)?;
    socket.set_read_timeout(Some(Duration::from_millis(700)))?;
    let mut question = vec![0, 1, 0, 0];
    question.extend(COOKIE);
    question.extend(&now().to_le_bytes()[..12]);
    for _ in 0..3 {
        socket.send(&question)?;
        let mut answer = [0; 512];
        if let Ok(count) = socket.recv(&mut answer)
            && let Some(ip) = read_answer(&answer[..count], &question[8..20])
        {
            return Ok(ip);
        }
    }
    Err(ErrorKind::TimedOut.into())
}

/// The address in an answer to the question with this number.
fn read_answer(answer: &[u8], number: &[u8]) -> Option<Ipv4Addr> {
    let (head, mut rest) = answer.split_at_checked(20)?;
    if head[..2] != [1, 1] || head[4..8] != COOKIE || head[8..20] != *number {
        return None;
    }
    while let Some((about, after)) = rest.split_at_checked(4) {
        let kind = u16::from_be_bytes([about[0], about[1]]);
        let length = usize::from(u16::from_be_bytes([about[2], about[3]]));
        let value = after.get(..length)?;
        // The second byte tells that it is of version 4; the address is mixed with the cookie.
        if kind == 0x0020 && length >= 8 && value[1] == 1 {
            let ip: [u8; 4] = std::array::from_fn(|i| value[4 + i] ^ COOKIE[i]);
            return Some(ip.into());
        }
        rest = after.get(length.next_multiple_of(4)..)?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::lobby::Lobby;
    use crate::replay::match_of;
    use crate::sim::maps::Choice;

    #[test]
    fn a_match_on_this_machine_is_found_and_forgotten() {
        let setup = match_of(Choice::named("plains", Some(2)).unwrap(), 3, 7);
        let mut lobby = Lobby::open(Ipv4Addr::LOCALHOST, 0, setup, 2000, "Anna").unwrap();
        let mut search = Search::at(lobby.port());
        let start = Instant::now();
        let mut wait = |lobby: &mut Option<&mut Lobby>, count: usize| {
            while search.list().len() != count {
                if let Some(lobby) = lobby {
                    lobby.tick();
                }
                search.tick();
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(5));
            }
            search.list()
        };
        let found = wait(&mut Some(&mut lobby), 1);
        assert_eq!(found[0].host, "Anna");
        assert_eq!(found[0].at.port(), lobby.port());
        assert!(
            found[0].fits && found[0].map.starts_with("plains"),
            "{}",
            found[0].map
        );
        drop(lobby);
        wait(&mut None, 0);
    }

    #[test]
    fn only_neighbours_are_answered() {
        let near = |ip: &str| is_near(ip.parse().unwrap());
        assert!(near("192.168.1.20") && near("10.0.0.3") && near("127.0.0.1"));
        assert!(!near("8.8.8.8") && !near("2001:db8::1"));
    }

    #[test]
    fn the_address_is_read_from_an_answer() {
        let number = [7; 12];
        let mut answer = vec![1, 1, 0, 20];
        answer.extend(COOKIE);
        answer.extend(number);
        // Something else before it, filled up to four bytes.
        answer.extend([0x80, 0x22, 0, 3, b'a', b'b', b'c', 0]);
        answer.extend([0, 0x20, 0, 8, 0, 1, 0, 0]);
        answer.extend([203 ^ 0x21, 0x12, 113 ^ 0xa4, 9 ^ 0x42]);
        assert_eq!(
            read_answer(&answer, &number),
            Some(Ipv4Addr::new(203, 0, 113, 9))
        );
        assert_eq!(read_answer(&answer, &[8; 12]), None);
        for end in 0..answer.len() {
            assert_eq!(read_answer(&answer[..end], &number), None);
        }
    }
}
