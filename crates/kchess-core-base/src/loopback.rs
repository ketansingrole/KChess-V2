//! Ending a connection to a loopback HTTP/1.1 server: the sign-in callbacks, and the local
//! fixtures the tests serve.

use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

/// How long a connection whose response is written waits for its client to hang up.
pub(crate) const HANG_UP_WAIT: Duration = Duration::from_secs(10);

/// Ends a connection whose response is written in full (`Connection: close`, with its length
/// known): waits for the client to hang up, then closes.
///
/// A server that closes first loses its response on some Windows PCs: there, a network filter
/// that inspects 127.0.0.1 (seen with AdGuard for Windows) turns a FIN that closely follows the
/// response into a reset, and the client reads `os error 10054` instead of what it was sent.
/// A client hangs up as soon as it has read such a response, so this rarely waits.
pub async fn close_after_client(socket: &mut TcpStream) {
    let mut rest = [0u8; 1024];
    let _ = tokio::time::timeout(HANG_UP_WAIT, async {
        while matches!(socket.read(&mut rest).await, Ok(read) if read > 0) {}
    })
    .await;
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::close_after_client;

}
