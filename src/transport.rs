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
    pub fn connected(&self) -> bool {
        self.socket.is_some()
    }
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
    /// Probe the nonblocking socket itself, including data whose readiness
    /// notification has not yet been delivered to the async runtime.
    pub fn discard(&self, data: &mut [u8]) -> io::Result<()> {
        use windows_sys::Win32::Networking::WinSock::{WSAGetLastError, recv};
        let socket = self.socket()?;
        // SAFETY: live socket and exclusive writable slice for the whole call.
        if unsafe {
            recv(
                socket.as_raw_socket() as usize,
                data.as_mut_ptr(),
                data.len().min(i32::MAX as usize) as i32,
                0,
            )
        } < 0
        {
            return Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() }));
        }
        Ok(())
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
        self.rebind_using(next, bind)
    }
    fn rebind_using(
        &mut self,
        next: Receive,
        mut acquire: impl FnMut(&Receive) -> io::Result<UdpSocket>,
    ) -> io::Result<()> {
        if next == self.settings && self.socket.is_some() {
            return Ok(());
        }
        let overlapping = self.socket.is_some() && self.settings.port == next.port;
        if overlapping {
            self.socket.take();
        }
        match acquire(&next) {
            Ok(socket) => {
                self.settings = next;
                self.socket = Some(socket);
                Ok(())
            }
            Err(err) => {
                if overlapping {
                    self.socket = Some(acquire(&self.settings).map_err(|restore| {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn overlapping_rebind_failure_and_restoration() {
        for restore in [true, false] {
            let probe = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            let old = Receive {
                interface: Interface::LocalOnly,
                port: probe.local_addr().unwrap().port().try_into().unwrap(),
            };
            drop(probe);
            let mut receiver = Receiver::new(old.clone()).unwrap();
            let next = Receive {
                interface: Interface::AllInterfaces,
                ..old.clone()
            };
            let mut attempts = Vec::new();
            let e = receiver
                .rebind_using(next.clone(), |settings| {
                    attempts.push(settings.clone());
                    if restore && *settings == old {
                        bind(settings)
                    } else {
                        Err(io::Error::other("injected bind failure"))
                    }
                })
                .unwrap_err();
            assert_eq!(attempts, [next, old.clone()]);
            assert_eq!(e.to_string().contains("restore:"), !restore);
            assert_eq!(receiver.connected(), restore);
            receiver.rebind(old.clone()).unwrap();
            let client = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            client
                .send_to(b"recovered", (Ipv4Addr::LOCALHOST, old.port.get()))
                .unwrap();
            let mut buf = [0; 16];
            let (n, _) =
                tokio::time::timeout(std::time::Duration::from_secs(2), receiver.recv(&mut buf))
                    .await
                    .unwrap()
                    .unwrap();
            assert_eq!(&buf[..n], b"recovered");
        }
    }
}
