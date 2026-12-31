//! Pairing two devices with a code: what the screen asks, and the pieces of `pair/` joined to the
//! database and to the device sync (`commands/sync.rs`, transport `pair`).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, State};

use super::sync::{claim_sync, now_unix, read_transport, record_sync_error, run_sync};
use super::AppState;
use crate::backup::secure_store;
use crate::error::AppError;
use crate::lock_util::LockRecover;
use crate::models::{PairCode, PairDevice, PairStatus, SyncReport};
use crate::pair::remote::{join, parse_address, PeerRemote};
use crate::pair::server::{serve, Code, Host, CODE_LIFE, DOCUMENT};
use crate::pair::wire::Hello;
use crate::pair::{self, discovery, Key, PairError, Pairing, Peer};
use crate::sync::engine;
use crate::sync::remote::LocalFolderRemote;

/// `sync_` keeps it out of the debug sandbox (`tools/sandbox/sanitize.mjs`).
const PAIRING: &str = "sync_pairing";
/// How often a client asks its host whether there is anything new.
const EVERY: Duration = Duration::from_secs(30);
/// Of those times, how many until it syncs without asking.
const ANYWAY: u32 = 20;

static CODE: Code = Code::none();
/// When each device was last heard of.
static HEARD: Mutex<BTreeMap<String, i64>> = Mutex::new(BTreeMap::new());
/// `Db::changes` when the last sync ended: another figure means this device has something new.
static SYNCED_AT: AtomicI64 = AtomicI64::new(-1);
/// The document this client saw last.
static SEEN_ETAG: Mutex<Option<String>> = Mutex::new(None);
static SERVER: tokio::sync::Mutex<Option<Server>> = tokio::sync::Mutex::const_new(None);

/// The keys of the clients, so that a request does not read the database. The listener and every
/// connection it opened look here.
type Keys = Arc<Mutex<HashMap<String, Key>>>;

struct Server {
    port: u16,
    keys: Keys,
    tasks: Vec<tauri::async_runtime::JoinHandle<()>>,
}

/// The secret is opened with the database free: on Android it may wait for the key store.
fn load(state: &AppState) -> Result<Pairing, AppError> {
    let stored = state.with_db(|db| Ok(db.get_setting(PAIRING)?))?;
    let plain = stored.map(|s| secure_store::unprotect(&s)).unwrap_or_default();
    // Copied from another computer it cannot be opened: not paired.
    Ok(serde_json::from_str(&plain).unwrap_or_default())
}

fn save(state: &AppState, pairing: &Pairing) -> Result<(), AppError> {
    let plain = serde_json::to_string(pairing).map_err(|e| AppError::Other(e.to_string()))?;
    let sealed = secure_store::protect(&plain);
    state.with_db(|db| if pairing.is_empty() { Ok(db.delete_setting(PAIRING)?) } else { Ok(db.set_setting(PAIRING, &sealed)?) })
}

pub(super) fn is_paired(state: &AppState) -> Result<bool, AppError> {
    Ok(!load(state)?.is_empty())
}

/// Changes what the sync goes through, forgetting the last one: the first with the new one joins both sides.
fn start_over(state: &AppState, transport: &str) -> Result<(), AppError> {
    state.with_db(|db| {
        db.save_sync_base(&BTreeMap::new())?;
        db.set_setting("sync_transport", transport)?;
        db.delete_setting("sync_last_error").ok();
        Ok(())
    })
}

fn device_name() -> String {
    let name = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else if cfg!(target_os = "android") {
        Some("Android".to_string())
    } else if cfg!(target_os = "macos") {
        Some("Mac".to_string())
    } else {
        std::fs::read_to_string("/proc/sys/kernel/hostname").ok()
    };
    pair::clean_name(&name.unwrap_or_default())
}

fn my_id(state: &AppState) -> Result<String, AppError> {
    state.with_db(|db| Ok(db.sync_device_id()?))
}

fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(super::backup_dir(app)?.join("paired"))
}

fn heard(id: &str) {
    HEARD.lock_or_recover().insert(id.to_string(), now_unix());
}

fn changes(state: &AppState) -> i64 {
    state.with_db(|db| Ok(db.changes()?)).unwrap_or(-1)
}

/// Called after every sync that went well.
pub(super) fn note_synced(state: &AppState) {
    SYNCED_AT.store(changes(state), Ordering::SeqCst);
}

struct AppHost {
    app: AppHandle,
    folder: PathBuf,
    id: String,
    keys: Keys,
}

impl AppHost {
    fn state(&self) -> State<'_, AppState> {
        self.app.state::<AppState>()
    }
}

impl Host for AppHost {
    fn me(&self) -> Hello {
        Hello { id: self.id.clone(), name: device_name() }
    }

    fn code(&self) -> &Code {
        &CODE
    }

    fn key_of(&self, client: &str) -> Option<Key> {
        self.keys.lock_or_recover().get(client).copied()
    }

    async fn add(&self, client: Peer) -> Result<(), PairError> {
        let other = |e: AppError| PairError::Other(e.into());
        let _alone = claim_sync().await.map_err(PairError::Other)?;
        let state = self.state();
        let mut pairing = load(&state).map_err(other)?;
        let first = pairing.clients.is_empty() || read_transport(&state).map_err(other)? != "pair";
        let (id, key) = (client.id.clone(), client.key());
        pairing.clients.retain(|c| c.id != id);
        pairing.clients.push(client);
        if first {
            // What an earlier pairing left is not what the devices of this one have.
            let _document = DOCUMENT.lock().await;
            let _ = std::fs::remove_dir_all(&self.folder);
            start_over(&state, "pair").map_err(other)?;
        }
        save(&state, &pairing).map_err(other)?;
        if let Some(key) = key {
            self.keys.lock_or_recover().insert(id.clone(), key);
        }
        heard(&id);
        let _ = self.app.emit("pair-changed", ());
        Ok(())
    }

    async fn left(&self, client: &str) {
        self.keys.lock_or_recover().remove(client);
        if let Err(e) = forget_client(&self.app, client) {
            crate::file_log::warn(&format!("[pair] could not forget a device: {e}"));
        }
        let app = self.app.clone();
        // On its own: this runs inside the server it may stop.
        tauri::async_runtime::spawn(async move { refresh_server(&app).await });
    }

    fn seen(&self, client: &str) {
        heard(client);
    }

    fn dirty(&self) -> bool {
        changes(&self.state()) != SYNCED_AT.load(Ordering::SeqCst)
    }

    async fn publish(&self) -> Result<(), String> {
        let _alone = claim_sync().await?;
        // The last device may have been removed while this one waited.
        if read_transport(&self.state())? != "pair" {
            return Err(PairError::Removed.into());
        }
        run_sync(&self.app, &self.state()).await.map(|_| ())
    }

    fn folder(&self) -> PathBuf {
        self.folder.clone()
    }
}

fn forget_client(app: &AppHandle, client: &str) -> Result<(), AppError> {
    let state = app.state::<AppState>();
    let mut pairing = load(&state)?;
    pairing.clients.retain(|c| c.id != client);
    save(&state, &pairing)?;
    if pairing.is_empty() && read_transport(&state)? == "pair" {
        start_over(&state, "off")?;
    }
    let _ = app.emit("pair-changed", ());
    Ok(())
}

/// Listens while there is a code on screen or a device paired with this one, and not otherwise.
pub(super) async fn refresh_server(app: &AppHandle) {
    let state = app.state::<AppState>();
    // Read with the server locked, or a removed key could come back from an older list.
    let mut server = SERVER.lock().await;
    let pairing = load(&state).unwrap_or_default();
    let hosting = !pairing.clients.is_empty() && read_transport(&state).is_ok_and(|t| t == "pair");
    let wanted = cfg!(desktop) && (hosting || CODE.current().is_some());
    if !wanted || server.is_some() {
        if !wanted {
            if let Some(stopped) = server.take() {
                // Open connections outlive the listener, and a later one has other keys.
                stopped.keys.lock_or_recover().clear();
                for task in stopped.tasks {
                    task.abort();
                }
            }
        }
        return;
    }
    match start_server(app, &pairing).await {
        Ok(started) => *server = Some(started),
        Err(e) => crate::file_log::warn(&format!("[pair] cannot listen: {e}")),
    }
}

async fn start_server(app: &AppHandle, pairing: &Pairing) -> Result<Server, String> {
    let id = my_id(&app.state::<AppState>()).map_err(String::from)?;
    let keys: Keys = Arc::new(Mutex::new(pairing.clients.iter().filter_map(|c| Some((c.id.clone(), c.key()?))).collect()));
    let host = Arc::new(AppHost { app: app.clone(), folder: folder(app)?, id: id.clone(), keys: keys.clone() });
    // Another copy of the app may have the usual port; the search tells the client which one it is.
    let listener = match tokio::net::TcpListener::bind(("0.0.0.0", pair::port())).await {
        Ok(listener) => listener,
        Err(_) => tokio::net::TcpListener::bind(("0.0.0.0", 0)).await.map_err(|e| e.to_string())?,
    };
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let mut tasks = vec![tauri::async_runtime::spawn(serve(listener, host))];
    match tokio::net::UdpSocket::bind(("0.0.0.0", pair::port())).await {
        Ok(socket) => {
            tasks.push(tauri::async_runtime::spawn(discovery::answer(socket, id, port, || CODE.current().is_some())));
        }
        Err(e) => crate::file_log::warn(&format!("[pair] cannot be found by itself, only by address: {e}")),
    }
    Ok(Server { port, keys, tasks })
}

async fn status(state: &AppState) -> Result<PairStatus, String> {
    let pairing = load(state)?;
    let role = if pairing.host.is_some() {
        "client"
    } else if !pairing.clients.is_empty() {
        "host"
    } else {
        "none"
    };
    let heard = HEARD.lock_or_recover().clone();
    let now = now_unix();
    let devices = pairing.host.iter().chain(&pairing.clients).map(|p| {
        let last_heard = heard.get(&p.id).copied();
        let online = last_heard.is_some_and(|at| now - at <= 3 * EVERY.as_secs() as i64);
        PairDevice { id: p.id.clone(), name: p.name.clone(), online }
    });
    let devices = devices.collect();
    let port = SERVER.lock().await.as_ref().map(|s| s.port);
    let code = CODE.current().map(|(code, left)| PairCode {
        code,
        seconds_left: left.as_secs(),
        address: discovery::own_address().zip(port).map(|(ip, port)| match port {
            pair::PORT => ip.to_string(),
            port => format!("{ip}:{port}"),
        }),
    });
    Ok(PairStatus { role: role.to_string(), name: device_name(), devices, code })
}

#[tauri::command]
pub async fn pair_status(state: State<'_, AppState>) -> Result<PairStatus, String> {
    status(&state).await
}

/// Shows a new code on this computer, which becomes the one the others go through.
#[tauri::command]
pub async fn pair_show_code(app: AppHandle, state: State<'_, AppState>) -> Result<PairStatus, String> {
    if cfg!(mobile) || load(&state)?.host.is_some() {
        return Err("pair:not-here".to_string());
    }
    CODE.show()?;
    refresh_server(&app).await;
    if SERVER.lock().await.is_none() {
        CODE.hide();
        return Err("pair:cannot-listen".to_string());
    }
    let later = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(CODE_LIFE + Duration::from_secs(1)).await;
        refresh_server(&later).await;
    });
    status(&state).await
}

#[tauri::command]
pub async fn pair_hide_code(app: AppHandle, state: State<'_, AppState>) -> Result<PairStatus, String> {
    CODE.hide();
    refresh_server(&app).await;
    status(&state).await
}

/// Pairs this device with the one that shows `code`. The first sync is the screen's to ask for.
#[tauri::command]
pub async fn pair_join(
    app: AppHandle,
    state: State<'_, AppState>,
    code: String,
    address: Option<String>,
) -> Result<PairStatus, String> {
    if !load(&state)?.clients.is_empty() {
        return Err("pair:not-here".to_string());
    }
    let code: String = code.chars().filter(char::is_ascii_digit).collect();
    if code.len() != 6 {
        return Err(PairError::WrongCode.into());
    }
    let address = match address.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        Some(address) => Some(parse_address(address, pair::port())?),
        None => None,
    };
    CODE.hide();
    let me = Hello { id: my_id(&state)?, name: device_name() };
    let host = join(&code, me, address, pair::port()).await?;
    {
        let _alone = claim_sync().await?;
        heard(&host.id);
        *SEEN_ETAG.lock_or_recover() = None;
        start_over(&state, "pair")?;
        save(&state, &Pairing { host: Some(host), clients: Vec::new() })?;
    }
    refresh_server(&app).await;
    status(&state).await
}

/// Forgets a device. What each one has stays as it is.
#[tauri::command]
pub async fn pair_remove(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<PairStatus, String> {
    let pairing = load(&state)?;
    if let Some(host) = pairing.host.filter(|h| h.id == id) {
        {
            let _alone = claim_sync().await?;
            save(&state, &Pairing::default())?;
            if read_transport(&state)? == "pair" {
                start_over(&state, "off")?;
            }
        }
        // If the host is off it keeps the name on its list, and it can be taken off there.
        let me = my_id(&state)?;
        tauri::async_runtime::spawn(async move {
            if let Ok(remote) = PeerRemote::connect(&host, &me, pair::port()).await {
                let _ = remote.leave().await;
            }
        });
    } else {
        let _alone = claim_sync().await?;
        forget_client(&app, &id)?;
        // Still claimed: the same device pairing again must not lose its new key.
        cut_off(SERVER.lock().await.as_ref(), &id);
    }
    refresh_server(&app).await;
    status(&state).await
}

/// Takes a removed device off the listener.
fn cut_off(server: Option<&Server>, client: &str) {
    // The connections already open look the key up after each request, so restarting the
    // listener is not enough and not needed.
    if let Some(server) = server {
        server.keys.lock_or_recover().remove(client);
    }
}

/// One sync through the pairing. The caller holds [`claim_sync`].
pub(super) async fn sync_paired(app: &AppHandle, state: &AppState, source_id: i64, now: i64) -> Result<SyncReport, String> {
    let mut pairing = load(state)?;
    let Some(host) = pairing.host.as_mut() else {
        if pairing.clients.is_empty() {
            return Err(PairError::Removed.into());
        }
        let _document = DOCUMENT.lock().await;
        return engine::sync_once(&state.db, source_id, &LocalFolderRemote::new(folder(app)?), now).await;
    };
    let remote = PeerRemote::connect(host, &my_id(state)?, pair::port()).await?;
    heard(&host.id);
    let address = Some(remote.address.to_string());
    if host.address != address {
        host.address = address;
        save(state, &pairing)?;
    }
    let report = engine::sync_once(&state.db, source_id, &remote, now).await?;
    *SEEN_ETAG.lock_or_recover() = remote.last_etag();
    Ok(report)
}

/// Whether there is something to bring or to take. An error is a device that is not there.
async fn anything_new(state: &AppState, host: &Peer) -> Result<bool, PairError> {
    let me = my_id(state).map_err(|e| PairError::Other(e.into()))?;
    let (etag, dirty) = PeerRemote::connect(host, &me, pair::port()).await?.peek().await?;
    heard(&host.id);
    Ok(dirty || changes(state) != SYNCED_AT.load(Ordering::SeqCst) || etag != *SEEN_ETAG.lock_or_recover())
}

/// Listens if this device is a host, and keeps a client in step for as long as the app is open.
pub fn spawn_pairing(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        refresh_server(&app).await;
        // The startup work goes first, as with the other transports.
        tokio::time::sleep(Duration::from_secs(20)).await;
        let mut round = 0;
        loop {
            let state = app.state::<AppState>();
            let paired = read_transport(&state).is_ok_and(|t| t == "pair");
            let host = if paired { load(&state).ok().and_then(|p| p.host) } else { None };
            if let Some(host) = host {
                let new = anything_new(&state, &host).await;
                round += 1;
                if matches!(new, Ok(true)) || (new.is_ok() && round % ANYWAY == 0) {
                    super::auto_sync(app.clone()).await;
                } else if new == Err(PairError::Removed) {
                    record_sync_error(&state, &PairError::Removed.to_string());
                }
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pair::remote::PeerRemote;

    struct Desk(Keys);

    impl Host for Desk {
        fn me(&self) -> Hello {
            Hello { id: "host".into(), name: "Desk".into() }
        }
        fn code(&self) -> &Code {
            &CODE
        }
        fn key_of(&self, client: &str) -> Option<Key> {
            self.0.lock_or_recover().get(client).copied()
        }
        async fn add(&self, _client: Peer) -> Result<(), PairError> {
            Ok(())
        }
        async fn left(&self, _client: &str) {}
        fn seen(&self, _client: &str) {}
        fn dirty(&self) -> bool {
            false
        }
        async fn publish(&self) -> Result<(), String> {
            Ok(())
        }
        fn folder(&self) -> PathBuf {
            std::env::temp_dir().join(format!("aot_pair_cut_{}", std::process::id()))
        }
    }

    #[test]
    fn removing_a_device_cuts_the_connection_it_has_open() {
        tauri::async_runtime::block_on(async {
            let keys: Keys = Arc::new(Mutex::new(HashMap::from([("client".to_string(), [3; 32]), ("other".to_string(), [3; 32])])));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let serving = tauri::async_runtime::spawn(serve(listener, Arc::new(Desk(keys.clone()))));
            let server = Some(Server { port: address.port(), keys, tasks: vec![serving] });
            let mut host = Peer::new("host".into(), "Desk", &[3; 32]);
            host.address = Some(address.to_string());
            let remote = PeerRemote::connect(&host, "client", 9).await.unwrap();
            let other = PeerRemote::connect(&host, "other", 9).await.unwrap();
            remote.peek().await.unwrap();

            cut_off(server.as_ref(), "client");
            assert_eq!(remote.peek().await.err(), Some(PairError::Offline));
            other.peek().await.unwrap();
            cut_off(server.as_ref(), "other");
            assert_eq!(other.peek().await.err(), Some(PairError::Offline));
        });
    }
}
