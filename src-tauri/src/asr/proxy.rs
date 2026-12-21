use crate::config::{Proxy, ProxyMode};
use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
};
use url::Url;

pub trait Transport: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Transport for T {}

pub async fn connect(target: &Url, cfg: &Proxy) -> Result<Box<dyn Transport>> {
    let host = target.host_str().context("ASR URL 缺少主机")?;
    let port = target.port_or_known_default().context("ASR URL 缺少端口")?;
    let proxy = match cfg.mode {
        ProxyMode::Direct => None,
        ProxyMode::Custom => Some(cfg.url.clone()),
        ProxyMode::System => {
            let system = tokio::task::spawn_blocking(system_proxy::Sysproxy::get_system_proxy)
                .await
                .map_err(|_| anyhow!("无法读取系统代理"))?
                .map_err(|_| anyhow!("无法读取系统代理"))?;
            let bypass = system
                .bypass
                .split([';', ','])
                .map(str::trim)
                .any(|pattern| {
                    pattern == host
                        || pattern == "*"
                        || (pattern == "<local>" && !host.contains('.'))
                        || pattern
                            .strip_prefix('*')
                            .is_some_and(|suffix| host.ends_with(suffix))
                });
            (system.enable && !bypass && !system.host.trim().is_empty() && system.port > 0).then(
                || {
                    let h = system.host.trim();
                    if h.contains("://") {
                        h.to_owned()
                    } else {
                        format!("http://{h}:{}", system.port)
                    }
                },
            )
        }
    };
    let Some(proxy) = proxy else {
        return Ok(Box::new(
            TcpStream::connect((host, port))
                .await
                .context("无法连接 ASR 主机")?,
        ));
    };
    let proxy = Url::parse(proxy.trim()).map_err(|_| anyhow!("ASR 代理 URL 无效"))?;
    let proxy_host = proxy.host_str().context("ASR 代理缺少主机")?;
    let proxy_port = proxy
        .port_or_known_default()
        .or_else(|| matches!(proxy.scheme(), "socks5" | "socks5h").then_some(1080))
        .context("ASR 代理缺少端口")?;
    let mut stream = TcpStream::connect((proxy_host, proxy_port))
        .await
        .context("无法连接 ASR 代理")?;
    match proxy.scheme() {
        "http" => http_connect(&mut stream, host, port, &proxy).await?,
        "socks5" | "socks5h" => socks_connect(&mut stream, host, port, &proxy).await?,
        _ => bail!("ASR 自定义代理支持 http、socks5 和 socks5h"),
    }
    Ok(Box::new(stream))
}

fn credentials(url: &Url) -> Result<(Vec<u8>, Vec<u8>)> {
    let decode = |value: &str| {
        let mut out = Vec::new();
        let mut bytes = value.as_bytes().iter().copied();
        while let Some(ch) = bytes.next() {
            if ch == b'%' {
                let hex = |b: u8| char::from(b).to_digit(16);
                let high = bytes.next().and_then(hex).context("代理凭据编码无效")?;
                let low = bytes.next().and_then(hex).context("代理凭据编码无效")?;
                out.push((high * 16 + low) as u8);
            } else {
                out.push(ch);
            }
        }
        Ok::<_, anyhow::Error>(out)
    };
    Ok((
        decode(url.username())?,
        decode(url.password().unwrap_or_default())?,
    ))
}

async fn http_connect(stream: &mut TcpStream, host: &str, port: u16, proxy: &Url) -> Result<()> {
    let authority = format!("{host}:{port}");
    let mut request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    let (mut user, password) = credentials(proxy)?;
    if !user.is_empty() || !password.is_empty() {
        user.push(b':');
        user.extend(password);
        request.push_str(&format!(
            "Proxy-Authorization: Basic {}\r\n",
            STANDARD.encode(user)
        ));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await?;
    let mut response = Vec::new();
    while !response.ends_with(b"\r\n\r\n") {
        if response.len() >= 16_384 {
            bail!("HTTP 代理响应过长");
        }
        response.push(stream.read_u8().await?);
    }
    let status = String::from_utf8_lossy(&response)
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok());
    if !status.is_some_and(|s| (200..300).contains(&s)) {
        bail!("HTTP 代理拒绝 CONNECT");
    }
    Ok(())
}

async fn socks_connect(stream: &mut TcpStream, host: &str, port: u16, proxy: &Url) -> Result<()> {
    let (user, password) = credentials(proxy)?;
    let has_auth = !user.is_empty() || !password.is_empty();
    stream
        .write_all(if has_auth { &[5, 2, 0, 2] } else { &[5, 1, 0] })
        .await?;
    let mut method = [0; 2];
    stream.read_exact(&mut method).await?;
    match method {
        [5, 0] => {}
        [5, 2] if has_auth => {
            let mut auth = vec![1, u8::try_from(user.len()).context("SOCKS 用户名过长")?];
            auth.extend(user);
            auth.push(u8::try_from(password.len()).context("SOCKS 密码过长")?);
            auth.extend(password);
            stream.write_all(&auth).await?;
            stream.read_exact(&mut method).await?;
            if method != [1, 0] {
                bail!("SOCKS 代理验证失败");
            }
        }
        _ => bail!("SOCKS 代理认证协议不兼容"),
    }
    let mut request = vec![5, 1, 0];
    let ip = match host.trim_matches(['[', ']']).parse().ok() {
        Some(ip) => Some(ip),
        None if proxy.scheme() == "socks5" => tokio::net::lookup_host((host, port))
            .await?
            .next()
            .map(|s| s.ip()),
        None => None,
    };
    match ip {
        Some(std::net::IpAddr::V4(ip)) => {
            request.push(1);
            request.extend(ip.octets());
        }
        Some(std::net::IpAddr::V6(ip)) => {
            request.push(4);
            request.extend(ip.octets());
        }
        None => {
            request.extend([3, u8::try_from(host.len()).context("ASR 主机名过长")?]);
            request.extend(host.bytes());
        }
    }
    request.extend(port.to_be_bytes());
    stream.write_all(&request).await?;
    let mut header = [0; 4];
    stream.read_exact(&mut header).await?;
    if header[0..3] != [5, 0, 0] {
        bail!("SOCKS 代理拒绝连接");
    }
    let address_len = match header[3] {
        1 => 4,
        4 => 16,
        3 => stream.read_u8().await? as usize,
        _ => bail!("SOCKS 代理地址格式无效"),
    };
    stream.read_exact(&mut vec![0; address_len + 2]).await?;
    Ok(())
}
