//! Lifetime of one logged-in game connection's socket: the writer loop, and a reader
//! that ends when the game side closes the connection (audit H2).
//!
//! The game thread closes a connection by dropping its [`crate::outbound::OutboundTx`]
//! handles (kick, takeover, idle timeout). That ends the writer, which half-closes the
//! socket. Before this module the reader kept waiting for the client to close its side:
//! a client that ignored the close, or a dead peer with nothing left to send, kept its
//! socket and task forever, and one account relogging in a loop could use up the
//! process's file descriptors.
//!
//! Now the reader stops as soon as the writer has ended. It then drains the socket for a
//! short linger, so the client can still read the last packets (closing a socket with
//! unread input resets it), and drops it.
//!
//! 772 reference: one communication thread per connection owns the whole socket and
//! closes it when the game marks the connection for logout (`communication.cc`
//! `CommunicationThread`); there is no half that lives on.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::oneshot;

use tfs_rust_common::{ConnId, ProtocolCaps, ProtocolVersion};

use crate::frame_coalesce::encode_coalesced_frames;
use crate::game_cmd_bus::GameCmdTx;
use crate::outbound::OutboundRx;
use crate::protocol_game::forward_game_packets_xtea;
use crate::xtea_tfs::RoundKeys;

/// Longest one batch may take to leave for the client. A peer that stopped reading
/// (or vanished) is dropped instead of holding the writer and its queue.
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the socket stays open after the writer ended, so the client can read the
/// last packets and close first.
pub const CLOSE_LINGER: Duration = Duration::from_secs(5);

/// Write queued batches until the game side closes the queue, a write fails or a write
/// takes longer than `write_timeout`; then half-close the socket. `_done` is dropped on
/// return, which tells the reader to stop.
pub async fn run_writer<W: AsyncWrite + Unpin>(
    mut batch_rx: OutboundRx,
    mut write: W,
    keys: RoundKeys,
    caps: ProtocolCaps,
    send_bytes: std::sync::Arc<AtomicU64>,
    write_timeout: Duration,
    _done: oneshot::Sender<()>,
) {
    // One `send()` per beat-batch (`communication.cc` `SendData` write loop).
    // Frames are XTEA'd in `send_buf` (no per-frame scratch copy).
    let mut send_buf = Vec::with_capacity(64 * 1024);
    while let Some(blobs) = batch_rx.recv().await {
        encode_coalesced_frames(&blobs, &keys, &caps, &mut send_buf);
        if send_buf.is_empty() {
            continue;
        }
        send_bytes.fetch_add(send_buf.len() as u64, Ordering::Relaxed);
        match tokio::time::timeout(write_timeout, write.write_all(&send_buf)).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => break,
            Err(_) => {
                tracing::debug!("game connection write timed out; closing");
                break;
            }
        }
    }
    let _ = tokio::time::timeout(write_timeout, write.shutdown()).await;
}

/// Forward client packets to the game thread until the client closes, or until the
/// writer has ended (`writer_done` resolves, also when its sender is dropped). In the
/// second case the socket is drained for `linger` and the function returns.
#[allow(clippy::too_many_arguments)]
pub async fn forward_until_writer_ends<R: AsyncRead + Unpin>(
    read: &mut R,
    conn_id: ConnId,
    cmd_tx: GameCmdTx,
    keys: &RoundKeys,
    version: ProtocolVersion,
    caps: &ProtocolCaps,
    recv_bytes: &AtomicU64,
    writer_done: oneshot::Receiver<()>,
    linger: Duration,
) -> std::io::Result<()> {
    tokio::select! {
        r = forward_game_packets_xtea(
            &mut *read, conn_id, cmd_tx.clone(), keys, version, caps, recv_bytes,
        ) => return r,
        _ = writer_done => {}
    }
    // The cancelled forwarder did not get to forget its ingress slot.
    cmd_tx.ingress().remove(conn_id);
    drain_until_eof(read, linger).await;
    Ok(())
}

/// Read and discard until the peer closes or `limit` has passed.
async fn drain_until_eof<R: AsyncRead + Unpin>(read: &mut R, limit: Duration) {
    let drain = async {
        let mut buf = [0u8; 4096];
        while matches!(read.read(&mut buf).await, Ok(n) if n > 0) {}
    };
    let _ = tokio::time::timeout(limit, drain).await;
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

    use super::*;
    use crate::game_cmd_bus::open_game_command_channels;
    use crate::outbound::OutboundTx;
    use crate::protocol_game::encrypt_xtea_game_frame;
    use crate::xtea_tfs::expand_key;

    fn caps() -> ProtocolCaps {
        ProtocolCaps::for_version(ProtocolVersion::V772)
    }

    /// The game side drops its sender (kick, takeover): the writer half-closes, and the
    /// reader must end even though the client never closes and keeps sending packets.
    #[tokio::test]
    async fn reader_ends_when_the_game_closes_the_connection() {
        let keys = expand_key(&[1, 2, 3, 4]);
        let (client, server) = duplex(64 * 1024);
        let (mut client_read, mut client_write) = tokio::io::split(client);
        let (mut server_read, server_write) = tokio::io::split(server);
        let (cmd_tx, mut game_rx, _ctrl_rx) = open_game_command_channels();
        let conn = ConnId(7);

        let (batch_tx, batch_rx) = OutboundTx::pair();
        let (done_tx, done_rx) = oneshot::channel();
        let writer = tokio::spawn(run_writer(
            batch_rx,
            server_write,
            keys,
            caps(),
            Arc::new(AtomicU64::new(0)),
            WRITE_TIMEOUT,
            done_tx,
        ));
        let recv = AtomicU64::new(0);
        let tx2 = cmd_tx.clone();
        let reader = tokio::spawn(async move {
            forward_until_writer_ends(
                &mut server_read,
                conn,
                tx2,
                &keys,
                ProtocolVersion::V772,
                &caps(),
                &recv,
                done_rx,
                Duration::from_millis(100),
            )
            .await
        });

        // A live client: its ping reaches the game thread.
        let ping = encrypt_xtea_game_frame(&[0x1E], &keys, &caps());
        client_write.write_all(&ping).await.unwrap();
        let got = tokio::time::timeout(Duration::from_secs(2), game_rx.recv())
            .await
            .expect("ping forwarded");
        assert!(got.is_some());
        cmd_tx.release_game_slot(conn);

        // The game closes the connection. The client ignores it and keeps sending.
        drop(batch_tx);
        let flood = tokio::spawn(async move {
            while client_write.write_all(&ping).await.is_ok() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });

        tokio::time::timeout(Duration::from_secs(2), writer)
            .await
            .expect("writer ends when its queue closes")
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), reader)
            .await
            .expect("reader must end once the writer has ended")
            .unwrap()
            .unwrap();

        // The client sees the close.
        let mut buf = [0u8; 16];
        let n = tokio::time::timeout(Duration::from_secs(2), client_read.read(&mut buf))
            .await
            .expect("client read returns")
            .unwrap_or(0);
        assert_eq!(n, 0, "client reads end of stream");
        flood.abort();
    }

    /// A peer that stops reading does not hold the writer forever.
    #[tokio::test]
    async fn writer_gives_up_on_a_peer_that_stopped_reading() {
        let keys = expand_key(&[1, 2, 3, 4]);
        // Tiny pipe and a client that never reads: the second write cannot finish.
        let (_client, server) = duplex(64);
        let (_server_read, server_write) = tokio::io::split(server);
        let (batch_tx, batch_rx) = OutboundTx::pair();
        let (done_tx, done_rx) = oneshot::channel();
        let writer = tokio::spawn(run_writer(
            batch_rx,
            server_write,
            keys,
            caps(),
            Arc::new(AtomicU64::new(0)),
            Duration::from_millis(100),
            done_tx,
        ));
        let payload: Arc<[u8]> = vec![0xAAu8; 4096].into();
        batch_tx.try_send(vec![payload]).unwrap();
        tokio::time::timeout(Duration::from_secs(3), writer)
            .await
            .expect("writer must time out instead of blocking forever")
            .unwrap();
        // The reader is told as well.
        assert!(
            done_rx.await.is_err(),
            "sender dropped when the writer ends"
        );
        drop(batch_tx);
    }
}
