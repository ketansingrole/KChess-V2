use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};

use crate::Request;

pub type Answering = Pin<Box<dyn Future<Output = ()> + Send>>;

pub type Answer = Arc<dyn Fn(Request, TcpStream) -> Answering + Send + Sync>;

pub async fn accept(listener: TcpListener, answer: Answer) {
    while let Ok((mut socket, _)) = listener.accept().await {
        let answer = Arc::clone(&answer);
        tokio::spawn(async move {
            if let Ok(Some(request)) = read_request(&mut socket).await {
                answer(request, socket).await;
            }
        });
    }
}

pub async fn read_request(socket: &mut TcpStream) -> std::io::Result<Option<Request>> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let head_end = loop {
        if let Some(at) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break at;
        }
        let read = socket.read(&mut chunk).await?;
        if read == 0 {
            return Ok(None);
        }
        buffer.extend_from_slice(&chunk[..read]);
    };
    let Some(mut request) = Request::from_head(&String::from_utf8_lossy(&buffer[..head_end]))
    else {
        return Ok(None);
    };
    let mut body = buffer[head_end + 4..].to_vec();
    if request
        .header("transfer-encoding")
        .is_some_and(|coding| coding.eq_ignore_ascii_case("chunked"))
    {
        request.body = read_chunked(socket, body).await?;
        return Ok(Some(request));
    }
    let length = request.content_length();
    while body.len() < length {
        let read = socket.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(length);
    request.body = String::from_utf8_lossy(&body).into_owned();
    Ok(Some(request))
}

async fn read_chunked(socket: &mut TcpStream, mut pending: Vec<u8>) -> std::io::Result<String> {
    let mut body = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        if let Some(line_end) = pending.windows(2).position(|window| window == b"\r\n") {
            let size =
                usize::from_str_radix(String::from_utf8_lossy(&pending[..line_end]).trim(), 16)
                    .unwrap_or(0);
            if size == 0 {
                return Ok(String::from_utf8_lossy(&body).into_owned());
            }
            let end = line_end + 2 + size + 2;
            if pending.len() >= end {
                body.extend_from_slice(&pending[line_end + 2..line_end + 2 + size]);
                pending.drain(..end);
                continue;
            }
        }
        let read = socket.read(&mut chunk).await?;
        if read == 0 {
            return Ok(String::from_utf8_lossy(&body).into_owned());
        }
        pending.extend_from_slice(&chunk[..read]);
    }
}
