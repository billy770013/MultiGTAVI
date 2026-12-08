//! Échange de positions avec le launcher BillyMultijoueur.
//! Aucun accès réseau n'a lieu sur le fil de script du jeu.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpStream};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default)]
pub struct Peer {
    pub position: [f32; 3],
    pub heading: f32,
    pub in_vehicle: bool,
    /// La cle du modele de sa voiture, 0 s'il est a pied. Ajoutee le
    /// 07/12/2026 : sans elle on sait qu'il roule, mais pas dans quoi.
    pub vehicle_model: u64,
}

// Le pont réseau attend 100 ms entre deux requêtes. Une fenêtre plus longue
// absorbe aussi le temps de réponse sans laisser le PNJ s'arrêter entre deux états.
const INTERPOLATION: Duration = Duration::from_millis(200);

#[derive(Default)]
struct Motion {
    from: Option<Peer>,
    to: Option<Peer>,
    started: Option<Instant>,
}

impl Motion {
    fn sample(&self, now: Instant) -> Option<Peer> {
        let to = self.to?;
        let (Some(from), Some(started)) = (self.from, self.started) else { return Some(to) };
        let t = (now.saturating_duration_since(started).as_secs_f32()
            / INTERPOLATION.as_secs_f32()).clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let turn = (to.heading - from.heading + 540.0).rem_euclid(360.0) - 180.0;
        Some(Peer {
            position: std::array::from_fn(|i| mix(from.position[i], to.position[i])),
            heading: (from.heading + turn * t).rem_euclid(360.0),
            in_vehicle: to.in_vehicle,
            vehicle_model: to.vehicle_model,
        })
    }

    fn update(&mut self, to: Option<Peer>, now: Instant) {
        let Some(next) = to else { *self = Self::default(); return };
        if self.to.is_some_and(|old| old.position == next.position
            && old.heading == next.heading && old.in_vehicle == next.in_vehicle
            && old.vehicle_model == next.vehicle_model) {
            return;
        }
        self.from = self.sample(now);
        self.to = Some(next);
        self.started = Some(now);
    }
}

#[derive(Default)]
struct State {
    local: Option<Peer>,
    camera: Option<[f32; 6]>,
    motion: Motion,
    last_reply: Option<Instant>,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static STARTED: OnceLock<bool> = OnceLock::new();

fn state() -> &'static Mutex<State> { STATE.get_or_init(|| Mutex::new(State::default())) }

pub fn publish(position: [f32; 3], heading: f32, in_vehicle: bool, vehicle_model: u64, camera: Option<[f32; 6]>) -> Option<Peer> {
    let active = *STARTED.get_or_init(start);
    if !active { return None; }
    let Ok(mut guard) = state().try_lock() else { return None };
    guard.local = Some(Peer { position, heading, in_vehicle, vehicle_model });
    guard.camera = camera;
    if guard.last_reply.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
        guard.motion.sample(Instant::now())
    } else {
        None
    }
}

fn start() -> bool {
    let Ok(port) = std::env::var("BILLY_MP_BRIDGE_PORT").unwrap_or_default().parse::<u16>() else { return false };
    let Ok(token) = std::env::var("BILLY_MP_BRIDGE_TOKEN") else { return false };
    if port == 0 || token.len() < 32 || !token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return false;
    }
    std::thread::Builder::new().name("billy-mp-network".into()).spawn(move || network(port, token)).is_ok()
}

fn network(port: u16, token: String) {
    loop {
        let local = state().lock().ok().and_then(|s| s.local.map(|p| (p, s.camera)));
        if let Some((local, camera)) = local {
            let reply = exchange(port, &token, local, camera);
            if let Ok(mut s) = state().lock() {
                match reply {
                    Some(remote) => {
                        let now = Instant::now();
                        s.motion.update(remote, now);
                        s.last_reply = Some(now);
                    }
                    None => { s.motion.update(None, Instant::now()); s.last_reply = None; }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn exchange(port: u16, token: &str, local: Peer, camera: Option<[f32; 6]>) -> Option<Option<Peer>> {
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let mut stream = TcpStream::connect_timeout(&address.into(), Duration::from_millis(500)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut body = Vec::with_capacity(41);
    for v in local.position.into_iter().chain([local.heading]) { body.extend_from_slice(&v.to_le_bytes()); }
    body.push(u8::from(local.in_vehicle));
    // La cle du modele, huit octets, juste apres. Un lanceur plus ancien
    // refusera la taille et le jeu se passera de voitures : pas de casse.
    body.extend_from_slice(&local.vehicle_model.to_le_bytes());
    if let Some(camera) = camera {
        for v in camera { body.extend_from_slice(&v.to_le_bytes()); }
    }
    let request = format!("POST /tick-bin HTTP/1.0\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all(request.as_bytes()).ok()?;
    stream.write_all(&body).ok()?;
    // Le pont lit jusqu'a la fin de la requete avant de repondre. Sans
    // demi-fermeture, les deux cotes attendent chacun la lecture de l'autre
    // et la position des joueurs distants n'arrive jamais dans le jeu.
    stream.shutdown(Shutdown::Write).ok()?;
    let mut response = Vec::new();
    stream.take(2048).read_to_end(&mut response).ok()?;
    if !response.starts_with(b"HTTP/1.0 200 ") && !response.starts_with(b"HTTP/1.1 200 ") { return None; }
    let offset = response.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    let data = &response[offset..];
    // 29 octets par voisin depuis le 07/12 (21 + la cle du modele). On
    // accepte encore 21 pour qu'un lanceur plus ancien reste utilisable.
    let large = data.len() >= 1 + data.first().copied().unwrap_or(0) as usize * 29;
    let taille = if large { 29 } else { 21 };
    if data.is_empty() || data.len() < 1 + data[0] as usize * taille { return None; }
    if data[0] == 0 { return Some(None); }
    let mut f = [0f32; 4];
    for (i, slot) in f.iter_mut().enumerate() {
        *slot = f32::from_le_bytes(data[1 + i * 4..5 + i * 4].try_into().ok()?);
        if !slot.is_finite() || slot.abs() > 1_000_000.0 { return None; }
    }
    let age = u32::from_le_bytes(data[17..21].try_into().ok()?);
    if age > 3000 { return Some(None); }
    let modele = if taille == 29 {
        u64::from_le_bytes(data[22..30].try_into().ok()?)
    } else {
        0
    };
    Some(Some(Peer {
        position: [f[0], f[1], f[2]],
        heading: f[3],
        in_vehicle: data[21] != 0,
        vehicle_model: modele,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn no_launcher_is_inactive() {
        assert!(exchange(1, "unused", Peer::default(), None).is_none());
    }

    #[test]
    fn bridge_responds_after_request_eof() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut request = Vec::new();
            stream.read_to_end(&mut request).unwrap();
            assert!(request.starts_with(b"POST /tick-bin HTTP/1.0\r\n"));
            let mut body = vec![1u8];
            for value in [10.0_f32, 20.0, 30.0, 90.0] {
                body.extend_from_slice(&value.to_le_bytes());
            }
            body.extend_from_slice(&0u32.to_le_bytes());
            body.push(0);
            let header = format!("HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
            stream.write_all(header.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        });
        let remote = exchange(port, "test", Peer::default(), None).unwrap().unwrap();
        assert_eq!(remote.position, [10.0, 20.0, 30.0]);
        server.join().unwrap();
    }

    #[test]
    fn movement_is_continuous_between_network_updates() {
        let start = Instant::now();
        let mut motion = Motion::default();
        motion.update(Some(Peer { position: [0.0, 0.0, 0.0], heading: 350.0, in_vehicle: false }), start);
        motion.update(Some(Peer { position: [1.0, 0.0, 0.0], heading: 10.0, in_vehicle: false }), start);
        let middle = motion.sample(start + Duration::from_millis(100)).unwrap();
        assert!((middle.position[0] - 0.5).abs() < 0.01);
        assert!(middle.heading < 1.0 || middle.heading > 359.0);
        let before = motion.sample(start + Duration::from_millis(70)).unwrap().position[0];
        motion.update(Some(Peer { position: [2.0, 0.0, 0.0], heading: 20.0, in_vehicle: false }),
                      start + Duration::from_millis(70));
        let after = motion.sample(start + Duration::from_millis(70)).unwrap().position[0];
        assert!((before - after).abs() < 0.001);
    }
}
