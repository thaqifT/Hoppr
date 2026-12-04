//! Minimal SOCKS5 client.
//!
//! Only CONNECT, no auth, but every address type: the WARP local proxy hands
//! out a fresh IPv6 /64 per connection, so IPv6 targets are the normal case
//! rather than the exception.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::error::{HopprError, Result};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

fn err(msg: impl Into<String>) -> HopprError {
    HopprError::Proxy(msg.into())
}

/// Open a tunnel through `proxy` to `host:port`.
pub async fn connect(proxy: SocketAddr, host: &str, port: u16) -> Result<TcpStream> {
    let mut stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(proxy))
        .await
        .map_err(|_| err(format!("socks5 connect to {proxy} timed out")))?
        .map_err(|e| err(format!("socks5 connect to {proxy}: {e}")))?;

    // A local listener must not add Nagle delay on top of a proxy chain.
    let _ = stream.set_nodelay(true);

    // Greeting: version 5, one method, no auth.
    stream.write_all(&[0x05, 0x01, 0x00]).await?;
    let mut resp = [0u8; 2];
    stream.read_exact(&mut resp).await?;
    if resp[0] != 0x05 {
        return Err(err("socks5: bad version in greeting"));
    }
    if resp[1] != 0x00 {
        return Err(err(format!(
            "socks5: proxy requires auth method {:#04x}",
            resp[1]
        )));
    }

    // CONNECT request with the correct address type.
    let mut req = vec![0x05, 0x01, 0x00];
    match host.parse::<Ipv4Addr>() {
        Ok(ip) => {
            req.push(0x01);
            req.extend_from_slice(&ip.octets());
        }
        Err(_) => match host.parse::<Ipv6Addr>() {
            Ok(ip) => {
                req.push(0x04);
                req.extend_from_slice(&ip.octets());
            }
            Err(_) => {
                if host.len() > 255 {
                    return Err(err("socks5: hostname too long"));
                }
                req.push(0x03);
                req.push(host.len() as u8);
                req.extend_from_slice(host.as_bytes());
            }
        },
    }
    req.extend_from_slice(&port.to_be_bytes());

    stream.write_all(&req).await?;

    // Reply: version, code, reserved, address type.
    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await?;
    if head[0] != 0x05 {
        return Err(err("socks5: bad version in reply"));
    }
    if head[1] != 0x00 {
        return Err(err(format!(
            "socks5: request failed, code {:#04x}",
            head[1]
        )));
    }

    // Consume the bound address so the stream starts clean.
    match head[3] {
        0x01 => {
            let mut skip = [0u8; 4 + 2];
            stream.read_exact(&mut skip).await?;
        }
        0x04 => {
            let mut skip = [0u8; 16 + 2];
            stream.read_exact(&mut skip).await?;
        }
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await?;
            let mut skip = vec![0u8; len[0] as usize + 2];
            stream.read_exact(&mut skip).await?;
        }
        other => return Err(err(format!("socks5: unknown address type {other:#04x}"))),
    }

    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn refuses_unreachable_proxy() {
        let addr: SocketAddr = "127.0.0.1:1".parse().unwrap();
        let r = connect(addr, "example.com", 443).await;
        assert!(r.is_err());
    }
}
