use crate::{
    config::{Endpoint, Interface, Receive},
    osc::{Message, encode},
};
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4},
    os::windows::io::AsRawSocket,
};
use tokio::net::UdpSocket;
use windows_sys::Win32::Networking::WinSock::{SO_EXCLUSIVEADDRUSE, SOL_SOCKET, setsockopt};

fn bind(receive: &Receive) -> io::Result<UdpSocket> {
    let ip = match receive.interface {
        Interface::LocalOnly => Ipv4Addr::LOCALHOST,
        Interface::AllInterfaces => Ipv4Addr::UNSPECIFIED,
    };
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    let enabled = 1i32;
    // socket2 owns the socket for this entire call, including error paths.
    if unsafe {
        setsockopt(
            socket.as_raw_socket() as usize,
            SOL_SOCKET,
            SO_EXCLUSIVEADDRUSE,
            (&raw const enabled).cast(),
            4,
        )
    } != 0
    {
        return Err(io::Error::from_raw_os_error(unsafe {
            windows_sys::Win32::Networking::WinSock::WSAGetLastError()
        }));
    }
    socket.bind(&SocketAddrV4::new(ip, receive.port.get()).into())?;
    socket.set_nonblocking(true)?;
    UdpSocket::from_std(socket.into())
}

pub struct Receiver {
    settings: Receive,
    socket: Option<UdpSocket>,
}
impl Receiver {
    fn socket(&self) -> io::Result<&UdpSocket> {
        self.socket
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "no receiver"))
    }
    pub async fn readable(&self) -> io::Result<()> {
        self.socket()?.readable().await
    }
    pub fn try_recv(&self, data: &mut [u8]) -> io::Result<(usize, std::net::SocketAddr)> {
        self.socket()?.try_recv_from(data)
    }
    pub fn new(settings: Receive) -> io::Result<Self> {
        let socket = bind(&settings)?;
        Ok(Self {
            settings,
            socket: Some(socket),
        })
    }
    pub async fn recv(&self, data: &mut [u8]) -> io::Result<(usize, std::net::SocketAddr)> {
        self.socket()?.recv_from(data).await
    }
    /// Only one socket is read at a time. A failed restore leaves the receiver disconnected.
    pub fn rebind(&mut self, next: Receive) -> io::Result<()> {
        if next == self.settings && self.socket.is_some() {
            return Ok(());
        }
        let overlapping = self.socket.is_some() && self.settings.port == next.port;
        if overlapping {
            self.socket.take();
        }
        match bind(&next) {
            Ok(socket) => {
                self.settings = next;
                self.socket = Some(socket);
                Ok(())
            }
            Err(err) => {
                if overlapping {
                    self.socket = Some(bind(&self.settings).map_err(|restore| {
                        io::Error::other(format!("bind: {err}; restore: {restore}"))
                    })?);
                }
                Err(err)
            }
        }
    }
}
pub struct Sender(UdpSocket);
impl Sender {
    pub async fn writable(&self) -> io::Result<()> {
        self.0.writable().await
    }
    pub fn try_packet(&self, bytes: &[u8], target: &Endpoint) -> io::Result<()> {
        let sent = self.0.try_send_to(
            bytes,
            SocketAddrV4::new(target.ip, target.port.get()).into(),
        )?;
        if sent != bytes.len() {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "partial UDP send"));
        }
        Ok(())
    }
    pub async fn new() -> io::Result<Self> {
        Ok(Self(UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?))
    }
    pub async fn send(
        &self,
        msg: &Message,
        default: &Endpoint,
        override_to: Option<&Endpoint>,
    ) -> io::Result<()> {
        let target = override_to.unwrap_or(default);
        let bytes = encode(msg).map_err(io::Error::other)?;
        loop {
            self.writable().await?;
            match self.try_packet(&bytes, target) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                result => return result,
            }
        }
    }
}
