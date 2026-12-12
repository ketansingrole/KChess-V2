use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

pub(crate) const HANG_UP_WAIT: Duration = Duration::from_secs(10);

pub async fn close_after_client(socket: &mut TcpStream) {
    let mut rest = [0u8; 1024];
    let _ = tokio::time::timeout(HANG_UP_WAIT, async {
        while matches!(socket.read(&mut rest).await, Ok(read) if read > 0) {}
    })
    .await;
}
