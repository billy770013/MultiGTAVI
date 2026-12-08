"""Private relay for the Billy multiplayer prototype.

Run behind a TLS reverse proxy. This process only listens on loopback.
It exchanges player snapshots; it does not run or modify the game.
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import http.server
import json
import math
import os
import secrets
import threading
import time
import urllib.parse
from dataclasses import dataclass

MAX_BODY = 4096
# **La voix.** Un bloc de 200 ms en 16 kHz mono 16 bits pese 6 400 octets,
# soit 8 534 une fois en base64 : il ne tient pas dans MAX_BODY, qui est
# taille pour une position. On lui donne donc sa propre limite.
MAX_VOICE_BODY = 32768
MAX_VOICE_PCM = 16000          # 0,5 s de son au plus par envoi
VOICE_KEEP_SECONDS = 6.0       # on ne garde que de quoi absorber le reseau
VOICE_MAX_FRAMES = 240
# **Les invitations.** Billy, le 07/12/2026 : « meme s'ils ont le zip ils
# peuvent rien faire ; moi depuis mon lanceur je cree un code d'invitation
# qui les connecte, ils verront absolument rien ». Plus de code permanent
# qui circule : un code par invite, qui expire, et qu'on peut couper.
INVITATION_HEURES_MAX = 168        # une semaine au plus
INVITATION_USAGES_MAX = 10
INVITATIONS_MAX = 40
STALE_SECONDS = 15
MAX_PLAYERS = 4
TICK_MIN_SECONDS = 0.05


@dataclass
class Player:
    ident: str
    name: str
    token_hash: str
    last_seen: float
    snapshot: dict | None = None
    last_update: float = 0.0


class Room:
    def __init__(self, password: str, clock=time.monotonic):
        if len(password) < 4:
            raise ValueError("Le code du salon doit contenir au moins 4 caractères.")
        self.salt = os.urandom(16)
        self.password_hash = hashlib.pbkdf2_hmac("sha256", password.encode(), self.salt, 200_000)
        self.clock = clock
        self.players: dict[str, Player] = {}
        self.attempts: dict[str, list[float]] = {}
        # Les derniers bouts de son, en memoire seulement : (numero, qui,
        # quand, son). Rien ne touche le disque, et tout vieillit vite.
        self.voice: list[tuple[int, str, float, bytes]] = []
        self.voice_seq = 0
        # code -> (fin, usages restants, pour qui)
        self.invitations: dict[str, tuple[float, int, str]] = {}
        self.lock = threading.RLock()

    def _prune(self):
        cutoff = self.clock() - STALE_SECONDS
        for ident, player in list(self.players.items()):
            if player.last_seen < cutoff:
                del self.players[ident]

    def _check_password(self, password: str, remote: str):
        now = self.clock()
        attempts = [t for t in self.attempts.get(remote, []) if now - t < 300]
        if len(attempts) >= 8:
            raise ApiError(429, "Trop d'essais. Réessaie dans cinq minutes.")
        candidate = hashlib.pbkdf2_hmac("sha256", password.encode(), self.salt, 200_000)
        if not hmac.compare_digest(candidate, self.password_hash):
            # **Seuls les ratages comptent.** Billy, le 07/12/2026, s'est
            # fait bloquer en testant : il entrait et ressortait du salon
            # avec le BON code, et chaque entree reussie le rapprochait du
            # ban. Compter les reussites ne protege de rien — un intrus,
            # lui, ne tombe jamais juste.
            self.attempts[remote] = attempts + [now]
            raise ApiError(401, "Mot de passe incorrect.")
        self.attempts.pop(remote, None)

    def join(self, name: str, password: str, remote: str, invitation: str = ""):
        if not isinstance(name, str) or not 1 <= len(name.strip()) <= 24 or any(ord(c) < 32 for c in name):
            raise ApiError(400, "Choisis un pseudo de 1 à 24 caractères.")
        if not isinstance(password, str) or len(password) > 256:
            raise ApiError(400, "Mot de passe invalide.")
        if not isinstance(invitation, str) or len(invitation) > 128:
            raise ApiError(400, "Invitation invalide.")
        with self.lock:
            if invitation:
                self._consommer_invitation(invitation, remote)
            else:
                self._check_password(password, remote)
            self._prune()
            if len(self.players) >= MAX_PLAYERS:
                raise ApiError(409, "Le salon est complet.")
            ident = secrets.token_hex(8)
            token = secrets.token_urlsafe(32)
            self.players[ident] = Player(ident, name.strip(), hashlib.sha256(token.encode()).hexdigest(), self.clock())
            return {"id": ident, "token": token, "tick_ms": 100, "timeout_seconds": STALE_SECONDS}

    def _auth(self, token: str):
        if not isinstance(token, str) or len(token) != 43:
            raise ApiError(401, "Session absente.")
        digest = hashlib.sha256(token.encode()).hexdigest()
        for player in self.players.values():
            if hmac.compare_digest(player.token_hash, digest):
                player.last_seen = self.clock()
                return player
        raise ApiError(401, "Session expirée.")

    def state(self, token: str, snapshot: dict | None = None):
        with self.lock:
            self._prune()
            me = self._auth(token)
            if snapshot is not None:
                if self.clock() - me.last_update < TICK_MIN_SECONDS:
                    raise ApiError(429, "Mises à jour trop fréquentes.")
                me.snapshot = validate_snapshot(snapshot)
                me.last_update = self.clock()
            peers = [{"id": p.ident, "name": p.name, "snapshot": p.snapshot,
                      "age_ms": round((self.clock() - p.last_update) * 1000) if p.snapshot else None}
                     for p in self.players.values() if p.ident != me.ident]
            return {"self": me.ident, "peers": peers, "players": len(self.players)}

    def creer_invitation(self, password: str, remote: str, heures: float, usages: int, pour: str):
        """Billy seul peut en creer : il donne le code du salon."""
        if not isinstance(pour, str) or len(pour) > 40 or any(ord(c) < 32 for c in pour):
            raise ApiError(400, "Nom d'invite invalide.")
        heures = max(0.25, min(float(heures or 24), INVITATION_HEURES_MAX))
        usages = max(1, min(int(usages or 1), INVITATION_USAGES_MAX))
        with self.lock:
            self._check_password(password, remote)
            self._nettoyer_invitations()
            if len(self.invitations) >= INVITATIONS_MAX:
                raise ApiError(429, "Trop d'invitations en cours.")
            code = secrets.token_urlsafe(18)
            self.invitations[code] = (self.clock() + heures * 3600, usages, pour.strip())
            return {"invitation": code, "heures": heures, "usages": usages, "pour": pour.strip()}

    def lister_invitations(self, password: str, remote: str):
        with self.lock:
            self._check_password(password, remote)
            self._nettoyer_invitations()
            maintenant = self.clock()
            return {"invitations": [
                {"code": c, "pour": pour, "usages": u,
                 "minutes": round((fin - maintenant) / 60)}
                for c, (fin, u, pour) in self.invitations.items()
            ]}

    def couper_invitation(self, password: str, remote: str, code: str):
        with self.lock:
            self._check_password(password, remote)
            if self.invitations.pop(code, None) is None:
                raise ApiError(404, "Invitation inconnue.")
            return {"ok": True}

    def _consommer_invitation(self, code: str, remote: str):
        """Une invitation vaut une entree, et s'use."""
        now = self.clock()
        essais = [t for t in self.attempts.get(remote, []) if now - t < 300]
        if len(essais) >= 8:
            raise ApiError(429, "Trop d'essais. Réessaie dans cinq minutes.")
        self._nettoyer_invitations()
        trouve = None
        for connu, valeur in self.invitations.items():
            if hmac.compare_digest(connu, code):
                trouve = (connu, valeur)
                break
        if trouve is None:
            self.attempts[remote] = essais + [now]
            raise ApiError(401, "Invitation inconnue, expirée ou déjà épuisée.")
        self.attempts.pop(remote, None)
        connu, (fin, usages, pour) = trouve
        if usages <= 1:
            del self.invitations[connu]
        else:
            self.invitations[connu] = (fin, usages - 1, pour)

    def _nettoyer_invitations(self):
        maintenant = self.clock()
        for code, (fin, _, _) in list(self.invitations.items()):
            if fin < maintenant:
                del self.invitations[code]

    def voice_push(self, token: str, pcm: bytes):
        """Depose un bout de son pour les AUTRES joueurs du salon."""
        if not pcm:
            raise ApiError(400, "Son vide.")
        if len(pcm) > MAX_VOICE_PCM:
            raise ApiError(413, "Bout de son trop long.")
        if len(pcm) % 2:
            raise ApiError(400, "Son invalide : il faut des echantillons de 16 bits.")
        with self.lock:
            me = self._auth(token)
            self.voice_seq += 1
            self.voice.append((self.voice_seq, me.name, self.clock(), pcm))
            self._prune_voice()
            return {"ok": True, "seq": self.voice_seq}

    def voice_pull(self, token: str, after: int):
        """Rend les bouts de son arrives depuis `after`, sauf les miens.

        Le curseur rendu est TOUJOURS le dernier numero connu, meme si rien
        n'est rendu : sans ca, un joueur qui se tait ferait tout relire a
        celui qui ecoute.
        """
        with self.lock:
            me = self._auth(token)
            self._prune_voice()
            frames = [{"name": qui, "audio": base64.b64encode(son).decode("ascii")}
                      for numero, qui, _, son in self.voice
                      if numero > after and qui != me.name][:48]
            return {"frames": frames, "next": self.voice_seq}

    def _prune_voice(self):
        """Oublie le son vieux de plus de quelques secondes."""
        limite = self.clock() - VOICE_KEEP_SECONDS
        self.voice = [f for f in self.voice if f[2] >= limite][-VOICE_MAX_FRAMES:]

    def leave(self, token: str):
        with self.lock:
            me = self._auth(token)
            del self.players[me.ident]
            return {"ok": True}


def validate_snapshot(data: dict):
    if not isinstance(data, dict):
        raise ApiError(400, "Position invalide.")
    xyz = data.get("position")
    if not isinstance(xyz, list) or len(xyz) != 3 or any(type(x) not in (int, float) or not math.isfinite(x) or abs(x) > 1_000_000 for x in xyz):
        raise ApiError(400, "Coordonnées invalides.")
    heading = data.get("heading", 0)
    if type(heading) not in (int, float) or not math.isfinite(heading) or abs(heading) > 360_000:
        raise ApiError(400, "Orientation invalide.")
    in_vehicle = data.get("in_vehicle", False)
    if type(in_vehicle) is not bool:
        raise ApiError(400, "État du véhicule invalide.")
    # La cle du modele de sa voiture, 0 a pied. Ajoutee le 07/12/2026 :
    # sans elle on sait qu'il roule, mais pas dans quoi, et l'autre joueur
    # le verrait assis dans le vide. C'est une cle de 64 bits, donc on
    # borne au lieu de faire confiance.
    modele = data.get("vehicle_model", 0)
    if type(modele) is not int or not 0 <= modele < (1 << 64):
        raise ApiError(400, "Modèle de véhicule invalide.")
    return {"position": [float(x) for x in xyz], "heading": float(heading) % 360,
            "in_vehicle": in_vehicle, "vehicle_model": modele}


class ApiError(Exception):
    def __init__(self, status, message):
        self.status, self.message = status, message


def make_handler(room: Room):
    class Handler(http.server.BaseHTTPRequestHandler):
        server_version = "BillyMultijoueur"

        def setup(self):
            super().setup()
            self.connection.settimeout(8)

        def log_message(self, *_):
            pass

        def reply(self, status, data):
            body = json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Cache-Control", "no-store")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def read_json(self, limite=MAX_BODY):
            try:
                n = int(self.headers.get("Content-Length", "0"))
                if not 0 < n <= limite:
                    raise ApiError(413, "Message trop grand ou vide.")
                value = json.loads(self.rfile.read(n))
                if not isinstance(value, dict):
                    raise ValueError
                return value
            except TimeoutError:
                raise ApiError(408, "Message interrompu.")
            except (ValueError, UnicodeDecodeError):
                raise ApiError(400, "JSON invalide.")

        def token(self):
            value = self.headers.get("Authorization", "")
            if not value.startswith("Bearer "):
                raise ApiError(401, "Session absente.")
            return value[7:]

        def handle_api(self):
            try:
                if self.command == "GET" and self.path == "/health":
                    return self.reply(200, {"ok": True})
                if self.command == "POST" and self.path == "/join":
                    data = self.read_json()
                    # The listener is loopback-only; Nginx overwrites this header.
                    remote = self.headers.get("X-Real-IP", self.client_address[0])
                    return self.reply(201, room.join(data.get("name"), data.get("password") or "",
                                                     remote, data.get("invitation") or ""))
                if self.command == "POST" and self.path == "/invitation":
                    data = self.read_json()
                    remote = self.headers.get("X-Real-IP", self.client_address[0])
                    return self.reply(201, room.creer_invitation(
                        data.get("password") or "", remote,
                        data.get("heures", 24), data.get("usages", 1), data.get("pour") or ""))
                if self.command == "POST" and self.path == "/invitations":
                    data = self.read_json()
                    remote = self.headers.get("X-Real-IP", self.client_address[0])
                    return self.reply(200, room.lister_invitations(data.get("password") or "", remote))
                if self.command == "POST" and self.path == "/invitation/couper":
                    data = self.read_json()
                    remote = self.headers.get("X-Real-IP", self.client_address[0])
                    return self.reply(200, room.couper_invitation(
                        data.get("password") or "", remote, data.get("code") or ""))
                if self.command == "GET" and self.path == "/state":
                    return self.reply(200, room.state(self.token()))
                if self.command == "POST" and self.path == "/state":
                    return self.reply(200, room.state(self.token(), self.read_json()))
                # **La voix du salon.** Le serveur ne fait que relayer :
                # il garde quelques secondes en memoire, jamais sur disque,
                # et chacun ne recoit que la voix des AUTRES.
                if self.command == "POST" and self.path == "/voice/push":
                    data = self.read_json(MAX_VOICE_BODY)
                    try:
                        pcm = base64.b64decode(data.get("audio", ""), validate=True)
                    except (ValueError, TypeError):
                        raise ApiError(400, "Son illisible.")
                    return self.reply(200, room.voice_push(self.token(), pcm))
                if self.command == "GET" and self.path.startswith("/voice/pull"):
                    query = urllib.parse.urlsplit(self.path).query
                    brut = urllib.parse.parse_qs(query).get("after", ["0"])[0]
                    try:
                        after = int(brut)
                    except ValueError:
                        raise ApiError(400, "Curseur invalide.")
                    return self.reply(200, room.voice_pull(self.token(), max(0, after)))
                if self.command == "POST" and self.path == "/leave":
                    return self.reply(200, room.leave(self.token()))
                raise ApiError(404, "Route inconnue.")
            except ApiError as exc:
                return self.reply(exc.status, {"error": exc.message})

        do_GET = handle_api
        do_POST = handle_api

    return Handler


def serve(password: str, port: int = 18761, host: str = "127.0.0.1"):
    if host not in ("127.0.0.1", "::1"):
        raise ValueError("Le serveur doit écouter localement derrière un proxy HTTPS.")
    server = http.server.ThreadingHTTPServer((host, port), make_handler(Room(password)))
    print(f"BillyMultijoueur écoute sur {host}:{server.server_port}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    password_file = os.environ.get("BILLY_MP_PASSWORD_FILE")
    password = open(password_file, encoding="utf-8").read().rstrip("\r\n") if password_file else os.environ.get("BILLY_MP_PASSWORD", "")
    serve(password, int(os.environ.get("BILLY_MP_PORT", "18761")))
