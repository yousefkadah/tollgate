//! A way for one container to reach a server on this machine's loopback address.
//!
//! With Docker Desktop, `host.docker.internal` reaches it already. With Docker Engine on
//! Linux, containers reach the host at the bridge's address only, where a server on
//! 127.0.0.1, as Tollgate's is by default, doesn't listen. Rather than have people open
//! their server to every network, a [`Forward`] listens on the bridge's address for as long
//! as a run's relay lives, takes connections from that relay alone, and passes them on.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// The most connections passed on at once, as many as the relay holds.
const MOST: usize = 64;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Passes one container's connections on to a server on this machine until dropped.
#[derive(Debug)]
pub(super) struct Forward {
    address: SocketAddr,
    server: SocketAddr,
    from: Arc<OnceLock<IpAddr>>,
    over: Arc<AtomicBool>,
    accepting: Option<JoinHandle<()>>,
}

impl Forward {
    /// Listens on `bridge`, a free port, for connections to this machine's `port`. `None`
    /// if there is no need: `bridge` isn't an address of this machine, because Docker runs in
    /// a machine of its own, or a server already answers there.
    pub(super) fn open(bridge: IpAddr, port: u16) -> Option<Forward> {
        let listener = TcpListener::bind((bridge, 0)).ok()?;
        let address = listener.local_addr().ok()?;
        // Someone who opened their server to containers may have a firewall that lets them
        // reach that port only.
        if address.port() == port || TcpStream::connect_timeout(&(bridge, port).into(), CONNECT_TIMEOUT).is_ok() {
            return None;
        }
        Forward::to(listener, SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
    }

    fn to(listener: TcpListener, server: SocketAddr) -> Option<Forward> {
        let address = listener.local_addr().ok()?;
        let from = Arc::new(OnceLock::new());
        let over = Arc::new(AtomicBool::new(false));
        let accepting = {
            let (from, over) = (Arc::clone(&from), Arc::clone(&over));
            thread::spawn(move || accept(&listener, server, &from, &over))
        };
        Some(Forward {
            address,
            server,
            from,
            over,
            accepting: Some(accepting),
        })
    }

    /// Where the container connects.
    pub(super) fn address(&self) -> SocketAddr {
        self.address
    }

    /// Whether the server behind it takes connections. The container can't tell: the forward
    /// takes its connection either way.
    pub(super) fn server_answers(&self) -> bool {
        TcpStream::connect_timeout(&self.server, CONNECT_TIMEOUT).is_ok()
    }

    /// Takes connections from `container`, and from nowhere else. Until this is called, and
    /// from any other address, a connection is closed at once.
    pub(super) fn allow(&self, container: IpAddr) {
        let _ = self.from.set(container);
    }
}

impl Drop for Forward {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        // Wakes the thread that waits for the next connection.
        let _ = TcpStream::connect_timeout(&self.address, CONNECT_TIMEOUT);
        if let Some(accepting) = self.accepting.take() {
            let _ = accepting.join();
        }
    }
}

fn accept(listener: &TcpListener, server: SocketAddr, from: &OnceLock<IpAddr>, over: &AtomicBool) {
    let open = Arc::new(AtomicUsize::new(0));
    loop {
        let accepted = listener.accept();
        if over.load(Ordering::SeqCst) {
            return;
        }
        let Ok((client, peer)) = accepted else {
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        if from.get() != Some(&peer.ip()) || open.load(Ordering::SeqCst) >= MOST {
            continue;
        }
        open.fetch_add(1, Ordering::SeqCst);
        let open = Arc::clone(&open);
        thread::spawn(move || {
            let _ = pass_on(client, server);
            open.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

/// Copies both ways until both sides are done.
fn pass_on(client: TcpStream, server: SocketAddr) -> io::Result<()> {
    let server = TcpStream::connect_timeout(&server, CONNECT_TIMEOUT)?;
    client.set_nodelay(true)?;
    server.set_nodelay(true)?;
    let (asks, takes) = (client.try_clone()?, server.try_clone()?);
    let asking = thread::spawn(move || copy(asks, takes));
    copy(server, client);
    let _ = asking.join();
    Ok(())
}

/// Copies `from` to `to` until it ends, then tells `to` there is no more. When `to` is gone,
/// `from` is told to stop too, so neither side waits for the other forever.
fn copy(mut from: TcpStream, mut to: TcpStream) {
    let copied = io::copy(&mut from, &mut to);
    let _ = to.shutdown(Shutdown::Write);
    if copied.is_err() {
        let _ = from.shutdown(Shutdown::Both);
        let _ = to.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    const HERE: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

    /// A server on loopback that answers each connection with what it was sent, in capitals.
    fn server() -> SocketAddr {
        let listener = TcpListener::bind((HERE, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            for mut client in listener.incoming().flatten() {
                let mut asked = String::new();
                if client.read_to_string(&mut asked).is_ok() {
                    let _ = client.write_all(asked.to_uppercase().as_bytes());
                }
            }
        });
        address
    }

    /// A forward to `server`. Only loopback is an address every machine has, so it stands in
    /// for the bridge, where [`Forward::open`] would find the server itself.
    fn forward(server: SocketAddr) -> Forward {
        Forward::to(TcpListener::bind((HERE, 0)).unwrap(), server).unwrap()
    }

    /// Whether nothing listens on `address` any more. A program another test starts at that
    /// moment holds a copy of every open socket until it runs, so it may take a moment.
    fn closes(address: SocketAddr) -> bool {
        (0..100).any(|_| {
            let closed = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).is_err();
            if !closed {
                thread::sleep(Duration::from_millis(50));
            }
            closed
        })
    }

    fn ask(address: SocketAddr) -> String {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let _ = stream.write_all(b"hello");
        let _ = stream.shutdown(Shutdown::Write);
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        answer
    }

    #[test]
    fn only_the_one_container_is_passed_on() {
        let server = server();
        let open = forward(server);
        assert_eq!(ask(open.address()), "", "nobody is allowed yet");
        open.allow(HERE);
        assert_eq!(ask(open.address()), "HELLO");
        assert_eq!(ask(open.address()), "HELLO");

        let other = forward(server);
        other.allow("172.17.0.9".parse().unwrap());
        assert_eq!(ask(other.address()), "", "another container reached the server");
    }

    #[test]
    fn it_knows_whether_the_server_is_there() {
        assert!(forward(server()).server_answers());
        let unused = TcpListener::bind((HERE, 0)).unwrap().local_addr().unwrap();
        assert!(closes(unused));
        assert!(!forward(unused).server_answers());
    }

    #[test]
    fn it_ends_when_dropped() {
        let forward = forward(server());
        forward.allow(HERE);
        let address = forward.address();
        drop(forward);
        assert!(closes(address));
    }

    #[test]
    fn nothing_listens_where_there_is_no_need() {
        // TEST-NET-1 is nobody's address.
        assert!(Forward::open("192.0.2.1".parse().unwrap(), 8000).is_none());
        assert!(
            Forward::open(HERE, server().port()).is_none(),
            "a server already answers there"
        );
    }
}
