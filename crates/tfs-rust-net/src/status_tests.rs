use std::net::Ipv4Addr;
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;
use crate::server::Server;

fn service() -> StatusService {
    let service = StatusService::new(StatusInfo {
        server_name: "Tom & \"Jerry\"".into(),
        ip: "127.0.0.1".into(),
        login_port: 7171,
        client: "8.60".into(),
        motd: "a < b\u{1}\nc".into(),
        max_players: 100,
        map_name: "forgotten".into(),
        rate_exp: 1.5,
        rate_skill: 3.0,
        ..StatusInfo::default()
    });
    service.set_counts(StatusCounts {
        players: 7,
        record: 12,
        monsters: 300,
        npcs: 40,
    });
    service
}

#[test]
fn the_answer_has_the_fields_of_tfs() {
    let xml = service().xml(Duration::from_secs(61));
    for part in [
        "<?xml version=\"1.0\"?><tsqp version=\"1.0\"><serverinfo uptime=\"61\" ip=\"127.0.0.1\"",
        "servername=\"Tom &amp; &quot;Jerry&quot;\" port=\"7171\"",
        "client=\"8.60\"/>",
        "<players online=\"7\" max=\"100\" peak=\"12\"/>",
        "<monsters total=\"300\"/><npcs total=\"40\"/>",
        "<rates experience=\"1.5\" skill=\"3\"",
        "<motd>a &lt; b\nc</motd></tsqp>",
    ] {
        assert!(xml.contains(part), "{part}: {xml}");
    }
}

#[test]
fn an_address_gets_one_answer_in_five_seconds() {
    let service = service();
    let peer = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
    let other = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2));
    let now = Instant::now();
    assert!(service.answer(peer, now).is_some());
    let soon = now + Duration::from_secs(4);
    assert!(service.answer(peer, soon).is_none());
    assert!(service.answer(other, soon).is_some());
    // A refused query does not make the wait longer.
    assert!(service.answer(peer, now + QUERY_PAUSE).is_some());
    let own = IpAddr::V4(Ipv4Addr::LOCALHOST);
    assert!(service.answer(own, now).is_some() && service.answer(own, now).is_some());
}

/// The bytes a server list sends, over a real connection.
#[tokio::test]
async fn a_status_port_answers_and_closes() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let task = tokio::spawn(async move {
        Server::from_listener(listener)
            .accept_loop_with_status(Arc::new(service()))
            .await;
    });
    let ask = async |bytes: &[u8]| {
        let mut stream = TcpStream::connect(addr).await.expect("connect");
        stream.write_all(bytes).await.expect("write");
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer).await;
        String::from_utf8(answer).expect("text")
    };
    let answer = ask(b"\x06\x00\xFF\xFFinfo").await;
    assert!(
        answer.starts_with("<?xml") && answer.ends_with("</tsqp>"),
        "{answer}"
    );
    assert_eq!(ask(b"\x03\x00\x01\xFF\x00").await, "");
    task.abort();
}

/// The default: the login port answers, and says nothing when the status is off.
#[tokio::test]
async fn the_login_port_answers_unless_it_is_off() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../key.pem");
    let pem = std::fs::read_to_string(path).expect("key.pem");
    let version = tfs_rust_common::ProtocolVersion::V860;
    for on in [true, false] {
        let cfg = crate::server::LoginWireConfig {
            rsa_private_key: crate::rsa::private_key_from_pkcs1_pem(&pem).expect("key"),
            db: tfs_rust_db::DbPool::lazy_for_tests().expect("pool"),
            password_hash: tfs_rust_db::PasswordHashConfig::default(),
            motd_num: 0,
            motd: String::new(),
            server_name: String::new(),
            public_ip: "127.0.0.1".into(),
            game_port: 7172,
            free_premium: false,
            protocol_version: version,
            protocol_caps: version.caps(),
            status: on.then(|| Arc::new(service())),
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let task = tokio::spawn(async move {
            Server::from_listener(listener)
                .accept_loop_with_login(cfg)
                .await;
        });
        let mut stream = TcpStream::connect(addr).await.expect("connect");
        stream
            .write_all(b"\x06\x00\xFF\xFFinfo")
            .await
            .expect("write");
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer).await;
        assert_eq!(answer.starts_with(b"<?xml"), on);
        task.abort();
    }
}
