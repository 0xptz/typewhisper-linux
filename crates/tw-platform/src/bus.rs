//! D-Bus connections that also get through older xdg-dbus-proxy versions.
//!
//! Inside Flatpak the app talks to the session bus through xdg-dbus-proxy.
//! zbus 6 sends the whole authentication handshake at once (`AUTH`,
//! `NEGOTIATE_UNIX_FD`, `BEGIN` and the `Hello` call), and xdg-dbus-proxy
//! before 0.1.6, which distributions such as Ubuntu 24.04 and Linux Mint 22
//! ship, takes what follows `BEGIN` for a message when it arrives before the
//! answers have gone out, and drops the connection ("Invalid message header
//! read"). zbus 6 has no way to wait (its changelog: "Drop the xdg-dbus-proxy
//! workarounds"), so the connections here run over a socket of their own that
//! holds back `BEGIN` until the bus has answered every command before it.
//! zbus still does the whole handshake itself, `Hello` included.

use std::io::{self, IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::net::Shutdown;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Duration;

use ashpd::zbus;
use async_io::{Async, Timer};
use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags,
};
use zbus::connection::socket::{ReadHalf, Socket, Split, WriteHalf};
use zbus::export::async_trait::async_trait;

/// The most file descriptors Linux passes in one message (`SCM_MAX_FD`).
const MAX_FDS: usize = 253;
const ANSWER_WAIT_LIMIT: Duration = Duration::from_secs(5);

/// The session bus, from `DBUS_SESSION_BUS_ADDRESS` or else
/// `$XDG_RUNTIME_DIR/bus`, as zbus finds it.
pub async fn session() -> zbus::Result<zbus::Connection> {
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS")
        .ok()
        .filter(|a| !a.is_empty())
        .or_else(|| {
            let runtime = std::env::var("XDG_RUNTIME_DIR").ok()?;
            Some(format!("unix:path={runtime}/bus"))
        });
    match address {
        Some(address) => connect(&address).await,
        None => zbus::Connection::session().await,
    }
}

/// A bus at `address`. Addresses other than unix sockets, which zbus also
/// supports, go to zbus as they are.
pub async fn connect(address: &str) -> zbus::Result<zbus::Connection> {
    let mut last_error = None;
    for entry in address.split(';').filter(|e| !e.is_empty()) {
        let Some(target) = UnixTarget::parse(entry) else {
            continue;
        };
        match target.connect() {
            Ok(stream) => {
                return zbus::connection::Builder::socket(BusSocket::new(stream)?)
                    .build()
                    .await;
            }
            Err(error) => last_error = Some(error),
        }
    }
    match last_error {
        Some(error) => Err(error.into()),
        None => zbus::connection::Builder::address(address).build().await,
    }
}

/// Where a `unix:` address points.
#[derive(Debug, PartialEq, Eq)]
enum UnixTarget {
    Path(Vec<u8>),
    Abstract(Vec<u8>),
}

impl UnixTarget {
    /// The socket of a `unix:path=…` or `unix:abstract=…` address, or `None`
    /// for any other transport or form.
    fn parse(entry: &str) -> Option<Self> {
        let options = entry.strip_prefix("unix:")?;
        for option in options.split(',') {
            let (key, value) = option.split_once('=')?;
            match key {
                "path" => return Some(Self::Path(unescape(value)?)),
                "abstract" => return Some(Self::Abstract(unescape(value)?)),
                _ => {}
            }
        }
        None
    }

    fn connect(&self) -> io::Result<UnixStream> {
        match self {
            Self::Path(path) => {
                use std::os::unix::ffi::OsStrExt;
                UnixStream::connect(std::ffi::OsStr::from_bytes(path))
            }
            Self::Abstract(name) => {
                use std::os::linux::net::SocketAddrExt;
                let address = std::os::unix::net::SocketAddr::from_abstract_name(name)?;
                UnixStream::connect_addr(&address)
            }
        }
    }
}

/// Undoes the `%xx` escapes of a D-Bus address value.
fn unescape(value: &str) -> Option<Vec<u8>> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(out)
}

/// A unix socket to a bus, which passes file descriptors as zbus's own does.
#[derive(Debug)]
struct BusSocket(Arc<Async<UnixStream>>);

impl BusSocket {
    fn new(stream: UnixStream) -> io::Result<Self> {
        Ok(Self(Arc::new(Async::new(stream)?)))
    }
}

impl Socket for BusSocket {
    type ReadHalf = Reader;
    type WriteHalf = Writer;

    fn split(self) -> Split<Reader, Writer> {
        Split::new(
            Reader(Arc::clone(&self.0)),
            Writer {
                stream: self.0,
                handshake: Some(0),
            },
        )
    }
}

#[derive(Debug)]
struct Reader(Arc<Async<UnixStream>>);

#[async_trait]
impl ReadHalf for Reader {
    async fn recvmsg(&mut self, buffer: &mut [u8]) -> io::Result<(usize, Vec<OwnedFd>)> {
        self.0.read_with(|s| receive(s.as_fd(), buffer)).await
    }

    fn can_pass_unix_fd(&self) -> bool {
        true
    }
}

#[derive(Debug)]
struct Writer {
    stream: Arc<Async<UnixStream>>,
    /// While the handshake runs, how many commands went out, each of which
    /// the bus answers with a line. `None` once `BEGIN` is out.
    handshake: Option<usize>,
}

#[async_trait]
impl WriteHalf for Writer {
    async fn sendmsg(&mut self, buffer: &[u8], fds: &[BorrowedFd<'_>]) -> io::Result<usize> {
        let Some(commands) = self.handshake else {
            return self
                .stream
                .write_with(|s| send(s.as_fd(), buffer, fds))
                .await;
        };
        let Some(begin) = find_begin(buffer) else {
            let written = self
                .stream
                .write_with(|s| send(s.as_fd(), buffer, fds))
                .await?;
            self.handshake = Some(commands + count_lines(&buffer[..written]));
            return Ok(written);
        };
        let (before, rest) = buffer.split_at(begin);
        write_all(&self.stream, before, fds).await?;
        let fds = if before.is_empty() { fds } else { &[] };
        wait_for_answers(
            &self.stream,
            commands + count_lines(before),
            ANSWER_WAIT_LIMIT,
        )
        .await?;
        self.handshake = None;
        write_all(&self.stream, rest, fds).await?;
        Ok(buffer.len())
    }

    async fn close(&mut self) -> io::Result<()> {
        match self.stream.get_ref().shutdown(Shutdown::Both) {
            Err(error) if error.kind() == io::ErrorKind::NotConnected => Ok(()),
            result => result,
        }
    }

    fn can_pass_unix_fd(&self) -> bool {
        true
    }

    fn can_resume_writes(&self) -> bool {
        true
    }
}

/// Where the `BEGIN` command starts in `buffer`, if it has one.
fn find_begin(buffer: &[u8]) -> Option<usize> {
    const BEGIN: &[u8] = b"BEGIN\r\n";
    (0..buffer.len().saturating_sub(BEGIN.len() - 1))
        .find(|&i| buffer[i..].starts_with(BEGIN) && (i == 0 || buffer[..i].ends_with(b"\r\n")))
}

fn count_lines(bytes: &[u8]) -> usize {
    bytes.windows(2).filter(|w| w == b"\r\n").count()
}

async fn write_all(
    stream: &Async<UnixStream>,
    mut bytes: &[u8],
    mut fds: &[BorrowedFd<'_>],
) -> io::Result<()> {
    while !bytes.is_empty() {
        let written = stream.write_with(|s| send(s.as_fd(), bytes, fds)).await?;
        if written == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        bytes = &bytes[written..];
        fds = &[];
    }
    Ok(())
}

/// Waits until the bus has sent `lines` answers, without taking them off the
/// socket: zbus reads them once it has written the whole handshake. Stops
/// after five seconds if the bus leaves an incomplete answer on the socket;
/// zbus then reads the answer and reports the error.
async fn wait_for_answers(
    stream: &Async<UnixStream>,
    lines: usize,
    limit: Duration,
) -> io::Result<()> {
    let answers = async {
        let mut before = 0;
        loop {
            let mut buffer = [0u8; 1024];
            let read = stream
                .read_with(|s| {
                    rustix::net::recv(s.as_fd(), &mut buffer[..], RecvFlags::PEEK)
                        .map(|(read, _)| read)
                        .map_err(io::Error::from)
                })
                .await?;
            if read == 0 || read == buffer.len() || count_lines(&buffer[..read]) >= lines {
                return Ok(());
            }
            // Part of the answers is in, and the socket stays readable while it
            // waits to be read; the rest follows in a moment.
            if read == before {
                Timer::after(Duration::from_millis(1)).await;
            }
            before = read;
        }
    };
    match futures_util::future::select(Box::pin(answers), Box::pin(Timer::after(limit))).await {
        futures_util::future::Either::Left((result, _)) => result,
        futures_util::future::Either::Right(_) => Ok(()),
    }
}

fn send(fd: BorrowedFd<'_>, bytes: &[u8], fds: &[BorrowedFd<'_>]) -> io::Result<usize> {
    if fds.is_empty() {
        return Ok(rustix::net::send(fd, bytes, SendFlags::NOSIGNAL)?);
    }
    let mut space = vec![MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(fds.len()))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !control.push(SendAncillaryMessage::ScmRights(fds)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "too many file descriptors",
        ));
    }
    Ok(rustix::net::sendmsg(
        fd,
        &[IoSlice::new(bytes)],
        &mut control,
        SendFlags::NOSIGNAL,
    )?)
}

fn receive(fd: BorrowedFd<'_>, buffer: &mut [u8]) -> io::Result<(usize, Vec<OwnedFd>)> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_FDS))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let message = rustix::net::recvmsg(
        fd,
        &mut [IoSliceMut::new(buffer)],
        &mut control,
        RecvFlags::CMSG_CLOEXEC,
    )?;
    let mut fds = Vec::new();
    for ancillary in control.drain() {
        if let RecvAncillaryMessage::ScmRights(received) = ancillary {
            fds.extend(received);
        }
    }
    if message.flags.contains(ReturnFlags::CTRUNC) {
        return Err(io::Error::other("file descriptors were cut off"));
    }
    Ok((message.bytes, fds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_answers_from_a_closed_bus_do_not_stall() {
        use std::io::Write;

        let (client, mut bus) = UnixStream::pair().unwrap();
        bus.write_all(b"REJECTED\r\n").unwrap();
        drop(bus);
        let client = Async::new(client).unwrap();

        let result = async_io::block_on(async {
            futures_util::future::select(
                Box::pin(wait_for_answers(&client, 2, Duration::from_millis(50))),
                Box::pin(Timer::after(Duration::from_secs(1))),
            )
            .await
        });
        assert!(matches!(
            result,
            futures_util::future::Either::Left((Ok(()), _))
        ));
    }

    #[test]
    fn parses_unix_addresses() {
        assert_eq!(
            UnixTarget::parse("unix:path=/run/user/1000/bus"),
            Some(UnixTarget::Path(b"/run/user/1000/bus".to_vec()))
        );
        assert_eq!(
            UnixTarget::parse("unix:abstract=/tmp/dbus-x%2cy,guid=0123"),
            Some(UnixTarget::Abstract(b"/tmp/dbus-x,y".to_vec()))
        );
        assert_eq!(UnixTarget::parse("unix:tmpdir=/tmp"), None);
        assert_eq!(UnixTarget::parse("tcp:host=localhost,port=1"), None);
    }

    #[test]
    fn finds_begin_at_a_line_start() {
        let handshake = b"\0AUTH EXTERNAL 31303030\r\nNEGOTIATE_UNIX_FD\r\nBEGIN\r\nl\x01";
        let begin = find_begin(handshake).unwrap();
        assert!(handshake[begin..].starts_with(b"BEGIN\r\n"));
        assert_eq!(count_lines(&handshake[..begin]), 2);
        assert_eq!(find_begin(b"BEGIN\r\n"), Some(0));
        assert_eq!(find_begin(b"AUTH XBEGIN\r\n"), None);
    }

    /// The handshake over a socket pair, with a bus that, like xdg-dbus-proxy
    /// 0.1.5, fails when `BEGIN` arrives before it answered what came before.
    #[test]
    fn waits_for_the_answers_before_begin() {
        use std::io::{BufRead, BufReader, Write};

        let (client, server) = UnixStream::pair().unwrap();
        let bus = std::thread::spawn(move || -> Result<(), String> {
            let mut reader = BufReader::new(server.try_clone().unwrap());
            let mut writer = server;
            let mut line = Vec::new();
            reader.read_until(b'\n', &mut line).unwrap();
            if !line.starts_with(b"\0AUTH EXTERNAL ") {
                return Err(format!("unexpected {line:?}"));
            }
            line.clear();
            reader.read_until(b'\n', &mut line).unwrap();
            if line != b"NEGOTIATE_UNIX_FD\r\n" {
                return Err(format!("unexpected {line:?}"));
            }
            // Time for a client that pipelines to send what follows.
            std::thread::sleep(Duration::from_millis(200));
            if !reader.buffer().is_empty() {
                return Err("BEGIN came before the answers".into());
            }
            let mut peek = [0u8; 1];
            let pending = rustix::net::recv(
                &writer,
                &mut peek[..],
                RecvFlags::PEEK | RecvFlags::DONTWAIT,
            );
            if matches!(pending, Ok((1, _))) {
                return Err("BEGIN came before the answers".into());
            }
            writer
                .write_all(b"OK 0123456789abcdef0123456789abcdef\r\nAGREE_UNIX_FD\r\n")
                .unwrap();
            line.clear();
            reader.read_until(b'\n', &mut line).unwrap();
            if line != b"BEGIN\r\n" {
                return Err(format!("unexpected {line:?}"));
            }
            Ok(())
        });
        let builder = zbus::connection::Builder::socket(BusSocket::new(client).unwrap());
        // The test bus hangs up after `BEGIN`, so `Hello` gets no answer.
        let _ = async_io::block_on(builder.build());
        assert_eq!(bus.join().unwrap(), Ok(()));
    }
}
