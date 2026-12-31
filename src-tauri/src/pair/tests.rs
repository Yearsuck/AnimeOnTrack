use super::discovery;
use super::remote::{join, parse_address, PeerRemote};
use super::server::{serve, Code, Host};
use super::wire::{Channel, Hello};
use super::*;
use crate::db::{test_support::insert_eps_seen_up_to, Db};
use crate::lock_util::LockRecover;
use crate::sync::engine::sync_once;
use crate::sync::remote::{LocalFolderRemote, SyncRemote};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::{TcpListener, UdpSocket};

fn run<T>(test: impl std::future::Future<Output = T>) -> T {
    tauri::async_runtime::block_on(test)
}

struct Device {
    db: Mutex<Db>,
    source: i64,
    code: Code,
    clients: Mutex<Vec<Peer>>,
    folder: PathBuf,
    synced: AtomicI64,
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn device(name: &str) -> Arc<Device> {
    let db = Db::open(":memory:").unwrap();
    let source = db.upsert_source("TioAnime", "https://tioanime.com", "tioanime").unwrap();
    let folder = std::env::temp_dir().join(format!("aot_pair_{}_{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let none = Default::default();
    Arc::new(Device { db: Mutex::new(db), source, code: Code::none(), clients: none, folder, synced: AtomicI64::new(0) })
}

impl Device {
    fn follow(&self, anilist: i64, seen: i64) {
        let db = self.db.lock().unwrap();
        let mut series = crate::db::test_support::mk_airing(&format!("anilist-{anilist}"), &format!("Show {anilist}"), None);
        series.url = format!("https://anilist.co/anime/{anilist}");
        let id = db.upsert_series(self.source, &series).unwrap();
        db.set_anilist_id(id, anilist).unwrap();
        insert_eps_seen_up_to(&db, id, 12, seen);
        db.set_followed_canonical(id, true).unwrap();
    }

    fn mark(&self, anilist: i64, episode: &str) {
        let db = self.db.lock().unwrap();
        let id: i64 = db.conn.query_row("SELECT id FROM series WHERE anilist_id=?1", [anilist], |r| r.get(0)).unwrap();
        db.set_seen_cascade(id, episode, true).unwrap();
    }

    fn seen(&self, anilist: i64) -> i64 {
        let sql = "SELECT COUNT(*) FROM episodes e JOIN series s ON s.id=e.series_id WHERE s.anilist_id=?1 AND e.seen=1";
        self.db.lock().unwrap().conn.query_row(sql, [anilist], |r| r.get(0)).unwrap()
    }

    fn followed(&self) -> Vec<i64> {
        let db = self.db.lock().unwrap();
        let mut rows = db.conn.prepare("SELECT anilist_id FROM series WHERE followed=1 ORDER BY 1").unwrap();
        let ids = rows.query_map([], |r| r.get(0)).unwrap();
        ids.map(Result::unwrap).collect()
    }
}

impl Host for Device {
    fn me(&self) -> Hello {
        Hello { id: "host".into(), name: "Desk".into() }
    }
    fn code(&self) -> &Code {
        &self.code
    }
    fn key_of(&self, client: &str) -> Option<Key> {
        self.clients.lock_or_recover().iter().find(|c| c.id == client)?.key()
    }
    async fn add(&self, client: Peer) -> Result<(), PairError> {
        self.clients.lock_or_recover().push(client);
        Ok(())
    }
    async fn left(&self, client: &str) {
        self.clients.lock_or_recover().retain(|c| c.id != client);
    }
    fn seen(&self, _client: &str) {}
    fn dirty(&self) -> bool {
        self.db.lock().unwrap().changes().unwrap() != self.synced.load(Ordering::SeqCst)
    }
    async fn publish(&self) -> Result<(), String> {
        let _alone = super::server::DOCUMENT.lock().await;
        sync_once(&self.db, self.source, &LocalFolderRemote::new(&self.folder), 1000).await?;
        self.synced.store(self.db.lock().unwrap().changes().unwrap(), Ordering::SeqCst);
        Ok(())
    }
    fn folder(&self) -> PathBuf {
        self.folder.clone()
    }
}

async fn hosting(host: &Arc<Device>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tauri::async_runtime::spawn(serve(listener, host.clone()));
    address
}

fn me() -> Hello {
    Hello { id: "client".into(), name: "Lap\ntop".into() }
}

async fn until(what: &str, mut ready: impl FnMut() -> bool) {
    for _ in 0..200 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("waited too long for {what}");
}

#[test]
fn a_code_pairs_two_devices_and_joins_their_libraries() {
    run(async {
        let (desk, laptop) = (device("join_host"), device("join_client"));
        desk.follow(1, 9);
        desk.follow(2, 1);
        laptop.follow(1, 3);
        laptop.follow(3, 2);
        let at = hosting(&desk).await;

        let code = desk.code.show().unwrap();
        assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()));
        let host = join(&code, me(), Some(at), 0).await.unwrap();
        assert_eq!((host.id.as_str(), host.name.as_str()), ("host", "Desk"));
        assert_eq!(desk.clients.lock().unwrap()[0].name, "Laptop");
        assert!(desk.code.current().is_none(), "a code is for one device");

        let remote = PeerRemote::connect(&host, "client", 0).await.unwrap();
        sync_once(&laptop.db, laptop.source, &remote, 2000).await.unwrap();
        // Nobody loses what they had seen, whoever was the first.
        assert_eq!((laptop.followed(), laptop.seen(1)), (vec![1, 2, 3], 9));
        until("the host to take what the client brought", || desk.followed() == [1, 2, 3]).await;
        assert_eq!(desk.seen(1), 9);

        // Both ways, with changes made after pairing.
        until("the host to be at rest", || !desk.dirty()).await;
        let (before, dirty) = remote.peek().await.unwrap();
        assert_eq!((before, dirty), (remote.last_etag(), false));
        desk.mark(1, "11");
        assert!(remote.peek().await.unwrap().1, "the host has something new");
        laptop.mark(3, "5");
        sync_once(&laptop.db, laptop.source, &remote, 3000).await.unwrap();
        assert_eq!(laptop.seen(1), 11);
    });
}

#[test]
fn a_wrong_code_is_refused_and_five_of_them_end_it() {
    run(async {
        let desk = device("wrong");
        let at = hosting(&desk).await;
        assert_eq!(join("123456", me(), Some(at), 0).await.err(), Some(PairError::NotFound), "no code on screen");

        let code = desk.code.show().unwrap();
        let wrong = if code == "000000" { "000001" } else { "000000" };
        for _ in 0..5 {
            assert_eq!(join(wrong, me(), Some(at), 0).await.err(), Some(PairError::WrongCode));
        }
        assert_eq!(join(&code, me(), Some(at), 0).await.err(), Some(PairError::NotFound), "the code is spent");
        assert!(desk.clients.lock().unwrap().is_empty());
    });
}

#[test]
fn only_paired_devices_reach_the_document() {
    run(async {
        let desk = device("removed");
        let at = hosting(&desk).await;
        let code = desk.code.show().unwrap();
        let host = join(&code, me(), Some(at), 0).await.unwrap();

        // Someone else with the name of the client, but without its key.
        let mut thief = Peer::new("host".into(), "Desk", &[7; 32]);
        thief.address = host.address.clone();
        assert_eq!(PeerRemote::connect(&thief, "client", 9).await.err(), Some(PairError::Offline));
        assert_eq!(PeerRemote::connect(&host, "nobody", 9).await.err(), Some(PairError::Removed));

        let remote = PeerRemote::connect(&host, "client", 9).await.unwrap();
        assert!(remote.put(b"not a document", None).await.is_err());
        desk.left("client").await;
        assert_eq!(remote.peek().await.err(), Some(PairError::Offline), "the open connection ends too");
    });
}

#[test]
fn a_removed_client_is_told_so_where_no_search_reaches_the_host() {
    run(async {
        let desk = device("told");
        let at = hosting(&desk).await;
        let code = desk.code.show().unwrap();
        let host = join(&code, me(), Some(at), 0).await.unwrap();
        desk.left("client").await;
        // Over Tailscale and the like a search finds nothing: the last address is all there is.
        assert_eq!(PeerRemote::connect(&host, "client", 9).await.err(), Some(PairError::Removed));
    });
}

#[test]
fn a_device_removed_while_it_waits_gets_nothing() {
    run(async {
        let desk = device("waits");
        let at = hosting(&desk).await;
        let code = desk.code.show().unwrap();
        let host = join(&code, me(), Some(at), 0).await.unwrap();
        let remote = PeerRemote::connect(&host, "client", 9).await.unwrap();
        // The host is busy with another sync: the answer waits for it.
        let busy = super::server::DOCUMENT.lock().await;
        let asked = tauri::async_runtime::spawn(async move { remote.get().await.is_ok() });
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        desk.clients.lock().unwrap().clear();
        drop(busy);
        assert!(!asked.await.unwrap());
    });
}

#[test]
fn a_code_is_tried_on_a_few_of_the_devices_that_answer_only() {
    run(async {
        let listener = TcpListener::bind("0.0.0.0:0").await.unwrap();
        let tcp = listener.local_addr().unwrap().port();
        let tried = Arc::new(AtomicI64::new(0));
        let count = tried.clone();
        tauri::async_runtime::spawn(async move {
            // Counted before it is hung up on, so that none is missing when `join` returns.
            while let Ok((stream, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                drop(stream);
            }
        });
        let socket = UdpSocket::bind("0.0.0.0:0").await.unwrap();
        let port = socket.local_addr().unwrap().port();
        tauri::async_runtime::spawn(async move {
            let mut buffer = [0u8; 512];
            while let Ok((_, from)) = socket.recv_from(&mut buffer).await {
                for n in 0..8 {
                    let here = format!("AOTP1!{{\"id\":\"host{n}\",\"port\":{tcp}}}");
                    let _ = socket.send_to(here.as_bytes(), from).await;
                }
            }
        });
        assert!(join("123456", me(), None, port).await.is_err());
        assert_eq!(tried.load(Ordering::SeqCst), 5);
    });
}

#[test]
fn a_client_that_leaves_is_forgotten() {
    run(async {
        let desk = device("leave");
        let at = hosting(&desk).await;
        let code = desk.code.show().unwrap();
        let host = join(&code, me(), Some(at), 0).await.unwrap();
        PeerRemote::connect(&host, "client", 0).await.unwrap().leave().await.unwrap();
        assert!(desk.clients.lock().unwrap().is_empty());
    });
}

#[test]
fn a_long_document_arrives_whole() {
    run(async {
        let (a, b) = tokio::io::duplex(4096);
        let body: Vec<u8> = (0..400_000u32).map(|n| n as u8).collect();
        let sent = body.clone();
        let host = tauri::async_runtime::spawn(async move {
            let mut channel = Channel::open(b, &[1; 32], b"x", true).await.unwrap();
            channel.receive::<Hello>().await.unwrap().1
        });
        let mut channel = Channel::open(a, &[1; 32], b"x", false).await.unwrap();
        channel.send(&me(), &sent).await.unwrap();
        assert!(host.await.unwrap() == body);
    });
}

#[test]
fn the_host_is_found_without_its_address() {
    run(async {
        let socket = UdpSocket::bind("0.0.0.0:0").await.unwrap();
        let port = socket.local_addr().unwrap().port();
        tauri::async_runtime::spawn(discovery::answer(socket, "host".into(), 4321, || false));
        let wait = Duration::from_millis(700);
        let found = discovery::find(Some("host"), port, wait).await.unwrap();
        assert_eq!(found.iter().map(|a| a.port()).collect::<Vec<_>>(), [4321]);
        // Another host, and nobody showing a code.
        assert!(discovery::find(Some("other"), port, wait).await.unwrap().is_empty());
        assert!(discovery::find(None, port, wait).await.unwrap().is_empty());
    });
}

#[test]
fn only_addresses_of_a_private_network_are_used() {
    assert_eq!(parse_address(" 192.168.1.20 ", 5).unwrap(), "192.168.1.20:5".parse().unwrap());
    assert_eq!(parse_address("10.0.0.2:99", 5).unwrap(), "10.0.0.2:99".parse().unwrap());
    assert!(parse_address("100.101.102.103", 5).is_ok(), "Tailscale");
    for bad in ["8.8.8.8", "100.128.0.1", "example.com", "", "::1"] {
        assert_eq!(parse_address(bad, 5), Err(PairError::BadAddress), "{bad}");
    }
}

#[test]
fn the_key_of_a_peer_survives_being_stored() {
    let pairing = Pairing { host: Some(Peer::new("a".into(), "  ", &[9; 32])), clients: vec![] };
    let back: Pairing = serde_json::from_str(&serde_json::to_string(&pairing).unwrap()).unwrap();
    assert!(back == pairing);
    let host = back.host.unwrap();
    assert_eq!((host.key(), host.name.as_str()), (Some([9; 32]), "AnimeOnTrack"));
}
