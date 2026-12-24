use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rsa::PrivateKey;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufWriter};
use tokio::net::{TcpListener, TcpStream};
use tracing::{debug, error, info, trace};

use tfs_rust_common::{ConnId, GameCommand, ProtocolCaps, ProtocolVersion};

use crate::accept_guard::{AcceptGuard, HANDSHAKE_TIMEOUT, PreauthPermit};
use crate::conn_teardown::{CLOSE_LINGER, WRITE_TIMEOUT, forward_until_writer_ends, run_writer};
use crate::game_challenge::{GameChallenge, send_game_challenge};
use crate::game_cmd_bus::GameCmdTx;
use crate::game_first_packet::{FirstClientPacket, LoginIdentity, parse_first_client_packet};
use crate::game_frame::{read_sized_payload, read_sized_payload_with_recv};
use crate::login_lockout::LoginLockout;
use crate::outbound::OutboundTx;
use crate::protocol_game::encrypt_xtea_game_frame;
use crate::protocol_login_out::{
    LoginSuccess, build_game_login_error, build_login_error, build_login_success,
};
use crate::status::{self, StatusService};
use crate::xtea_tfs::expand_key;

/// Per-connection writer registry — I/O thread insert/remove only; game thread mirrors via commands (GL-3).
pub type OutRegistry = Arc<Mutex<HashMap<ConnId, OutboundTx>>>;

pub struct Server {
    listener: TcpListener,
}

/// RSA + game thread + DB + per-connection outgoing writers (`src/connection.cpp` send path).
#[derive(Clone)]
pub struct GameWireConfig {
    pub cmd_tx: GameCmdTx,
    pub rsa_private_key: PrivateKey,
    pub db: tfs_rust_db::DbPool,
    pub password_hash: tfs_rust_db::PasswordHashConfig,
    pub out_registry: OutRegistry,
    pub motd_num: u32,
    pub motd: String,
    pub server_name: String,
    pub public_ip: String,
    pub game_port: u16,
    pub free_premium: bool,
    pub protocol_version: ProtocolVersion,
    pub protocol_caps: ProtocolCaps,
    /// Recv/send byte counters for corpus `NetLoadCheck` (`communication.cc:141-229`).
    pub recv_bytes: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub send_bytes: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

/// Login port: character list only (`src/protocollogin.cpp`).
#[derive(Clone)]
pub struct LoginWireConfig {
    pub rsa_private_key: PrivateKey,
    pub db: tfs_rust_db::DbPool,
    pub password_hash: tfs_rust_db::PasswordHashConfig,
    pub motd_num: u32,
    pub motd: String,
    pub server_name: String,
    pub public_ip: String,
    pub game_port: u16,
    pub free_premium: bool,
    pub protocol_version: ProtocolVersion,
    pub protocol_caps: ProtocolCaps,
    /// Set when server lists ask on this port too.
    pub status: Option<Arc<StatusService>>,
}

/// Wait after a failed `accept` before trying again.
const ACCEPT_ERROR_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);

static NEXT_CONN_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

impl Server {
    pub async fn bind(addr: &str) -> anyhow::Result<Self> {
        let listener = TcpListener::bind(addr).await?;
        info!("TFS Rust Server listening on {}", addr);
        Ok(Self { listener })
    }

    pub fn from_listener(listener: TcpListener) -> Self {
        Self { listener }
    }

    pub fn local_addr(&self) -> std::io::Result<std::net::SocketAddr> {
        self.listener.local_addr()
    }

    pub async fn accept_loop(&mut self) {
        self.accept_loop_inner(None, None, None).await;
    }

    pub async fn accept_loop_with_game(&mut self, wire: GameWireConfig) {
        self.accept_loop_inner(Some(wire), None, None).await;
    }

    pub async fn accept_loop_with_login(&mut self, wire: LoginWireConfig) {
        self.accept_loop_inner(None, Some(wire), None).await;
    }

    /// A port of its own for the queries of server lists.
    pub async fn accept_loop_with_status(&mut self, status: Arc<StatusService>) {
        self.accept_loop_inner(None, None, Some(status)).await;
    }

    async fn accept_loop_inner(
        &mut self,
        game: Option<GameWireConfig>,
        login: Option<LoginWireConfig>,
        status: Option<Arc<StatusService>>,
    ) {
        let guard = AcceptGuard::global();
        loop {
            match self.listener.accept().await {
                Ok((stream, addr)) => {
                    // TFS `Ban::acceptConnection` + pre-auth cap (audit M1).
                    let Some(permit) = guard.admit(addr.ip(), std::time::Instant::now()) else {
                        trace!(%addr, "connection refused by accept limits");
                        drop(stream);
                        continue;
                    };
                    let game = game.clone();
                    let login = login.clone();
                    let status = status.clone();
                    let peer = addr;
                    tokio::spawn(async move {
                        let r = match (game, login) {
                            (Some(w), _) => handle_game_connection(stream, w, permit).await,
                            (None, Some(l)) => handle_login_connection(stream, l, permit).await,
                            _ => match status {
                                // The permit lasts as long as the query.
                                Some(s) => {
                                    let _permit = permit;
                                    handle_status_connection(stream, &s).await
                                }
                                None => drain_connection(stream).await,
                            },
                        };
                        if let Err(e) = r {
                            // Debug, not error: any client can trigger these (audit M2).
                            debug!(%peer, error = %e, "connection ended with error");
                        }
                    });
                }
                Err(e) => {
                    error!("Error accepting connection: {}", e);
                    // Out of file descriptors fails again at once: pause so the loop
                    // does not spin an I/O thread and flood the log until sockets free up.
                    tokio::time::sleep(ACCEPT_ERROR_PAUSE).await;
                }
            }
        }
    }
}

/// Peer IPv4 packed like `players.lastip` / `Player:getIp()` (octets a.b.c.d as an LE `u32`).
/// `0` when the peer is not IPv4 or unknown.
fn packed_peer_ipv4(stream: &TcpStream) -> u32 {
    match stream.peer_addr() {
        Ok(std::net::SocketAddr::V4(v)) => u32::from_le_bytes(v.ip().octets()),
        Ok(std::net::SocketAddr::V6(v)) => v
            .ip()
            .to_ipv4_mapped()
            .map_or(0, |ip| u32::from_le_bytes(ip.octets())),
        Err(_) => 0,
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

async fn drain_connection(mut stream: TcpStream) -> anyhow::Result<()> {
    let mut buf = [0u8; 4096];
    loop {
        let n = stream.read(&mut buf).await?;
        if n == 0 {
            trace!("peer closed connection");
            break;
        }
        trace!("received {} bytes (protocol parse not yet wired)", n);
    }
    let _ = stream.shutdown().await;
    Ok(())
}

async fn handle_status_connection(
    mut stream: TcpStream,
    status: &StatusService,
) -> anyhow::Result<()> {
    let body = tokio::time::timeout(HANDSHAKE_TIMEOUT, read_sized_payload(&mut stream)).await??;
    if body.is_some_and(|b| status::is_query(&b)) {
        send_status(&mut stream, status).await?;
    }
    Ok(())
}

/// The answer is bare text, without the length bytes of other packets.
async fn send_status(stream: &mut TcpStream, status: &StatusService) -> anyhow::Result<()> {
    let peer = stream.peer_addr()?.ip().to_canonical();
    if let Some(xml) = status.answer(peer, std::time::Instant::now()) {
        tokio::time::timeout(WRITE_TIMEOUT, stream.write_all(xml.as_bytes())).await??;
        stream.shutdown().await?;
    }
    Ok(())
}

async fn handle_login_connection(
    mut stream: TcpStream,
    cfg: LoginWireConfig,
    permit: PreauthPermit,
) -> anyhow::Result<()> {
    trace!(
        version = %cfg.protocol_version,
        "login connection accept"
    );
    let peer = stream.peer_addr().ok().map(|a| a.ip());
    let first_body =
        match tokio::time::timeout(HANDSHAKE_TIMEOUT, read_sized_payload(&mut stream)).await {
            Ok(Ok(Some(b))) => b,
            Ok(Ok(None)) => return Ok(()),
            Ok(Err(e)) => return Err(e.into()),
            Err(_) => return Err(anyhow::anyhow!("login handshake timed out")),
        };

    if let Some(status) = &cfg.status
        && status::is_query(&first_body)
    {
        return send_status(&mut stream, status).await;
    }

    let parsed = parse_first_client_packet(&first_body, &cfg.rsa_private_key, &cfg.protocol_caps)
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    let FirstClientPacket::Login {
        xtea_key,
        identity,
        password,
        operating_system: _,
        otclient_v8: _,
    } = parsed
    else {
        let _ = stream.shutdown().await;
        return Err(anyhow::anyhow!("login port: expected login packet"));
    };

    let round_keys = expand_key(&xtea_key);
    let now_i = std::time::Instant::now();
    // 772 refuses a blocked IP address or a disabled account before it looks at the
    // password, and counts the refused attempt (`login_lockout`).
    let lockout = LoginLockout::global();
    let account_label = identity.as_display();
    if let Some(lock) = lockout.check(peer, &account_label, now_i) {
        lockout.note_failure(peer, &account_label, now_i);
        let plain = build_login_error(&cfg.protocol_caps, lock.message());
        let frame = encrypt_xtea_game_frame(&plain, &round_keys, &cfg.protocol_caps);
        stream.write_all(&frame).await?;
        return Ok(());
    }
    // Account identity is capability-gated: 1098 logs in by account name, 772 by account number
    // (`docs/PROTOCOL_VERSIONING.md` §2.2). Auth is the only version-specific DB surface (§3.4).
    let auth = match &identity {
        LoginIdentity::AccountName(name) => {
            tfs_rust_db::loginserver_authentication(&cfg.db, &cfg.password_hash, name, &password)
                .await
        }
        LoginIdentity::AccountNumber(number) => {
            tfs_rust_db::loginserver_authentication_by_number(
                &cfg.db,
                &cfg.password_hash,
                *number,
                &password,
            )
            .await
        }
    }
    .map_err(|e| anyhow::anyhow!(e))?;
    if auth.is_none() {
        lockout.note_failure(peer, &account_label, now_i);
    }
    drop(permit);

    let now = unix_now();
    // A banished account or IP gets no character list (772 login codes 10 and 12,
    // `communication.cc:775-794`; TFS `ProtocolLogin::getCharacterList` / `onRecvFirstMessage`).
    let refusal = match &auth {
        Some((account_id, _, _)) => {
            let ip = packed_peer_ipv4(&stream);
            tfs_rust_db::account_login_refusal(&cfg.db, *account_id, ip, now)
                .await
                .map_err(|e| anyhow::anyhow!(e))?
        }
        None => None,
    };

    let (read_half, mut write_half) = stream.into_split();
    let ticks = (now / 30) as u32;

    let account_display = identity.as_display();
    let plain = match (auth, refusal) {
        (None, _) => build_login_error(
            &cfg.protocol_caps,
            "Account name or password is not correct.",
        ),
        (Some(_), Some(refusal)) => build_login_error(&cfg.protocol_caps, refusal.message()),
        (Some((_, chars, prem)), None) => build_login_success(
            &cfg.protocol_caps,
            &LoginSuccess {
                motd_num: cfg.motd_num,
                motd: &cfg.motd,
                account_name: &account_display,
                password: &password,
                token: "",
                ticks,
                server_name: &cfg.server_name,
                ip: &cfg.public_ip,
                game_port: cfg.game_port,
                characters: &chars,
                premium_ends_at: prem,
                free_premium: cfg.free_premium,
                now_unix: now,
            },
        ),
    };

    let frame = encrypt_xtea_game_frame(&plain, &round_keys, &cfg.protocol_caps);
    write_half.write_all(&frame).await?;
    write_half.flush().await?;
    drop(write_half);
    drop(read_half);
    Ok(())
}

async fn handle_game_connection(
    stream: TcpStream,
    wire: GameWireConfig,
    permit: PreauthPermit,
) -> anyhow::Result<()> {
    // Corpus: `communication.cc:1354` sets `TCP_NODELAY=1` on the *accepted* fd (also `:1504`
    // on listen). TFS/TVP only set `acceptor->set_option(no_delay(true))` (`server.cpp:160`)
    // and never the client socket — Linux usually inherits it, other kernels may not, which
    // is why the decompile sets both. App coalesce (`frame_coalesce`) is the batcher; Nagle
    // is not. Walk smoothness needs the write to leave the host without a delayed-ACK stall.
    let _ = stream.set_nodelay(true);
    let peer_ip = packed_peer_ipv4(&stream);
    let conn_id = ConnId(NEXT_CONN_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    trace!(
        conn_id = conn_id.0,
        version = %wire.protocol_version,
        "game connection accept"
    );
    // 772 `AssignFreeConnection` at accept; the slot is freed when this task ends.
    let _conn_slot = wire.cmd_tx.assign_conn_slot(conn_id);
    let mut stream = BufWriter::new(stream);

    let challenge: Option<GameChallenge> =
        send_game_challenge(&mut stream, &wire.protocol_caps).await?;
    stream.flush().await?;

    let mut stream = stream.into_inner();

    let first_body = match tokio::time::timeout(
        HANDSHAKE_TIMEOUT,
        read_sized_payload_with_recv(&mut stream, Some(&wire.recv_bytes)),
    )
    .await
    {
        Ok(Ok(Some(b))) => b,
        Ok(Ok(None)) => {
            let _ = stream.shutdown().await;
            return Ok(());
        }
        Ok(Err(e)) => return Err(e.into()),
        Err(_) => return Err(anyhow::anyhow!("game handshake timed out")),
    };

    let parsed = parse_first_client_packet(&first_body, &wire.rsa_private_key, &wire.protocol_caps)
        .map_err(|e| anyhow::anyhow!("conn {}: first packet parse: {e}", conn_id.0))?;

    let game = match parsed {
        FirstClientPacket::Game(g) => g,
        FirstClientPacket::Login { .. } => {
            return Err(anyhow::anyhow!(
                "game port: received login-shaped packet; use the login port for account login"
            ));
        }
    };

    // 1098 echoes the `0x1F` challenge in the first game packet; 772 sends none, so only verify the
    // echo when we actually issued a challenge (`caps.prelogin_challenge`).
    if let Some(challenge) = challenge
        && (game.challenge_ts != challenge.timestamp || game.challenge_rand != challenge.random)
    {
        return Err(anyhow::anyhow!("game login challenge mismatch"));
    }

    let peer = stream.peer_addr().ok().map(|a| a.ip());
    let now_i = std::time::Instant::now();
    // 772 `PerformRegistration` login codes 7 and 9 (`communication.cc:752-773`): a
    // disabled account or blocked IP address is told so before the password is checked.
    let lockout = LoginLockout::global();
    let account_label = game.identity.as_display();
    if let Some(lock) = lockout.check(peer, &account_label, now_i) {
        lockout.note_failure(peer, &account_label, now_i);
        let plain = build_game_login_error(lock.message());
        let frame =
            encrypt_xtea_game_frame(&plain, &expand_key(&game.xtea_key), &wire.protocol_caps);
        let _ = stream.write_all(&frame).await;
        let _ = stream.shutdown().await;
        return Err(anyhow::anyhow!("game login refused: {}", lock.message()));
    }
    let acc = match &game.identity {
        LoginIdentity::AccountName(name) => {
            tfs_rust_db::gameworld_authentication(
                &wire.db,
                &wire.password_hash,
                name,
                &game.password,
                &game.character_name,
            )
            .await
        }
        LoginIdentity::AccountNumber(number) => {
            tfs_rust_db::gameworld_authentication_by_number(
                &wire.db,
                &wire.password_hash,
                *number,
                &game.password,
                &game.character_name,
            )
            .await
        }
    }
    .map_err(|e| anyhow::anyhow!(e))?;
    if acc.is_none() {
        lockout.note_failure(peer, &account_label, now_i);
    }
    drop(permit);
    // 772 `PerformRegistration` answers a refused login with `LOGIN_MESSAGE_ERROR` and
    // closes (`communication.cc:746-794`): code 6 wrong password, 10 account banished,
    // 11 name lock, 12 IP banished.
    let refusal_text = match acc {
        None => Some("Accountnumber or password is not correct."),
        Some(account_id) => tfs_rust_db::game_login_refusal(
            &wire.db,
            account_id,
            &game.character_name,
            peer_ip,
            unix_now(),
        )
        .await
        .map_err(|e| anyhow::anyhow!(e))?
        .map(tfs_rust_db::LoginRefusal::message),
    };
    if let Some(text) = refusal_text {
        let plain = build_game_login_error(text);
        let frame =
            encrypt_xtea_game_frame(&plain, &expand_key(&game.xtea_key), &wire.protocol_caps);
        let _ = stream.write_all(&frame).await;
        let _ = stream.shutdown().await;
        return Err(anyhow::anyhow!("game login refused: {text}"));
    }

    let xtea_key = game.xtea_key;
    let character_name = game.character_name.clone();

    let (read_half, write_half) = stream.into_split();
    let round_keys = expand_key(&xtea_key);
    let caps = wire.protocol_caps;

    let (batch_tx, batch_rx) = OutboundTx::pair();
    {
        let mut g = wire
            .out_registry
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g.insert(conn_id, batch_tx);
    }
    wire.cmd_tx
        .send(GameCommand::RegisterOutputSink { conn_id })
        .map_err(|_| anyhow::anyhow!("game command channel closed"))?;

    // The writer ends when the game thread closes the connection; the reader below
    // ends with it (`conn_teardown`).
    let (writer_done_tx, writer_done_rx) = tokio::sync::oneshot::channel();
    tokio::spawn(run_writer(
        batch_rx,
        write_half,
        round_keys,
        caps,
        wire.send_bytes.clone(),
        WRITE_TIMEOUT,
        writer_done_tx,
    ));

    wire.cmd_tx
        .send(GameCommand::PlayerLogin {
            conn_id,
            name: character_name,
            operating_system: game.operating_system,
            otclient_v8: game.otclient_v8,
            peer_ip,
        })
        .map_err(|_| anyhow::anyhow!("game command channel closed"))?;

    let mut read_half = read_half;
    match forward_until_writer_ends(
        &mut read_half,
        conn_id,
        wire.cmd_tx.clone(),
        &round_keys,
        wire.protocol_version,
        &caps,
        &wire.recv_bytes,
        writer_done_rx,
        CLOSE_LINGER,
    )
    .await
    {
        Ok(()) => {}
        Err(e) => {
            tracing::warn!(
                ?e,
                conn_id = conn_id.0,
                "game packet forward ended with error"
            );
        }
    }

    // TCP connection dropped (client crash / disconnect). Send PlayerDisconnect so the
    // game loop removes the creature from the map — otherwise it stays as a ghost that
    // other players see (no name, no health bar) and desyncs their client.
    //
    // Unregister the writer *before* the disconnect (audit M5): a `PlayerLoaded` that
    // lands between the two must already see the connection as gone, or it would spawn
    // a body onto a connection whose disconnect was handled.
    wire.out_registry
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(&conn_id);
    let _ = wire
        .cmd_tx
        .send(GameCommand::UnregisterOutputSink { conn_id });
    let _ = wire.cmd_tx.send(GameCommand::PlayerDisconnect {
        conn_id,
        display_effect: false,
        stop_fight: false,
    });
    Ok(())
}
