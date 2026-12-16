"""Library Link. Read an authorized LAN music folder without provider access.

Use a private, user-only settings directory outside the library. Pair on a
trusted LAN and keep the code private. Remove pair.txt to rotate the secret.
"""
import argparse
import datetime
import hashlib
import hmac
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import ipaddress
import json
import os
from pathlib import Path
import re
import secrets
from socketserver import TCPServer
import ssl
import stat
import tempfile
import threading
import time

LIMIT = 512 * 1024 * 1024
MAX_SONGS = 5000
EXT = set("mp3 flac wav wave ogg oga m4a mp4 aac aif aiff caf mka".split())
LAN = tuple(map(ipaddress.ip_network, ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16")))
UTC = datetime.timezone.utc


def local_ip(text):
    ip = ipaddress.IPv4Address(text)
    if not any(ip in network for network in LAN):
        raise ValueError("A private LAN IPv4 address is required")
    return ip


def check(path):
    if not path.is_absolute() or ".." in path.parts or str(path).startswith("\\\\"):
        raise ValueError("Use absolute local directories")
    for component in (*reversed(path.parents), path):
        try:
            info = component.lstat()
        except FileNotFoundError:
            continue
        if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
            raise ValueError("Links and reparse points are excluded")
    return path


def regular(path, limit):
    info = check(path).lstat()
    if (not stat.S_ISREG(info.st_mode) or info.st_nlink != 1
            or not 0 < info.st_size <= limit or getattr(info, "st_file_attributes", 0) & 2):
        raise ValueError("Not a visible regular file")
    return info


def save(path, data):
    fd, name = tempfile.mkstemp(dir=path.parent)
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(data)
        os.replace(name, path)
    finally:
        Path(name).unlink(missing_ok=True)


def identity(base, address):
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization as ser
    from cryptography.hazmat.primitives.asymmetric import ec
    from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID

    def pem(key):
        return key.private_bytes(ser.Encoding.PEM, ser.PrivateFormat.PKCS8, ser.NoEncryption())

    now = datetime.datetime.now(UTC)
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "FR-OS Library Link CA")])

    def issue(key, ca_key, root):
        subject = name if root else x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, str(address))])
        builder = (x509.CertificateBuilder().issuer_name(name).subject_name(subject)
                   .public_key(key.public_key()).serial_number(x509.random_serial_number())
                   .not_valid_before(now - datetime.timedelta(minutes=5))
                   .not_valid_after(now + datetime.timedelta(days=3650 if root else 90))
                   .add_extension(x509.BasicConstraints(root, 0 if root else None), True)
                   .add_extension(x509.KeyUsage(True, False, False, False, False,
                                                root, root, False, False), True)
                   .add_extension(x509.SubjectKeyIdentifier.from_public_key(key.public_key()), False)
                   .add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key(
                       ca_key.public_key()), False))
        if not root:
            builder = (builder.add_extension(x509.SubjectAlternativeName([x509.IPAddress(address)]), False)
                       .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]), False))
        return builder.sign(ca_key, hashes.SHA256())

    keyfile, derfile, pairfile = (check(base / n) for n in ("ca.key", "ca.der", "pair.txt"))
    if not keyfile.exists() and not derfile.exists():
        ca_key = ec.generate_private_key(ec.SECP256R1())
        ca = issue(ca_key, ca_key, True)
        save(keyfile, pem(ca_key))
        save(derfile, ca.public_bytes(ser.Encoding.DER))
    else:
        ca_key = ser.load_pem_private_key(keyfile.read_bytes(), None)
        ca = x509.load_der_x509_certificate(derfile.read_bytes())
        if ca_key.public_key().public_numbers() != ca.public_key().public_numbers():
            raise ValueError("CA identity mismatch")
    der = ca.public_bytes(ser.Encoding.DER)
    prefix = hashlib.sha256(der).hexdigest()[:8]
    if not pairfile.exists():
        save(pairfile, (prefix + secrets.token_hex(4)).encode())
    code = pairfile.read_text("ascii").strip()
    if not re.fullmatch(prefix + "[a-f0-9]{8}", code):
        raise ValueError("Pairing identity mismatch")
    leaf = ec.generate_private_key(ec.SECP256R1())
    cert = issue(leaf, ca_key, False)
    save(base / "server.key", pem(leaf))
    save(base / "server.pem", cert.public_bytes(ser.Encoding.PEM))
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_cert_chain(base / "server.pem", base / "server.key")
    return der, ("Bearer " + code[8:]).encode(), context


def label(path, root, digest, size):
    for folder in path.parents:
        if folder.name.casefold() in {"tidal", "soundcloud"}:
            return folder.name.casefold()
        if folder == root:
            break
    for record, field, count, value in (
        (path.parent / ".lucida" / (path.name + ".json"), "track_id", "size", "tidal"),
        (path.with_name(path.name + ".source.json"), "soundcloud_id", "bytes", "soundcloud"),
    ):
        try:
            regular(record, 65536)
            item = json.loads(record.read_bytes())
            if (isinstance(item, dict) and item.get("sha256") == digest
                    and item.get(count) == size and type(item[count]) is int
                    and re.fullmatch(r"[1-9][0-9]{0,19}", str(item.get(field)))):
                return value
        except (OSError, ValueError, RecursionError):
            pass
    return "local"


def stamp(info):
    return info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns


def inspect_file(path, root, cache):
    before = regular(path, LIMIT)
    version = stamp(before)
    if cache and cache[0] == version:
        digest = cache[1]["id"]
    else:
        sha = hashlib.sha256()
        with path.open("rb") as f:
            if stamp(os.fstat(f.fileno())) != version:
                raise ValueError()
            remaining = before.st_size
            while remaining:
                block = f.read(min(remaining, 1024 * 1024))
                if not block:
                    raise ValueError()
                sha.update(block)
                remaining -= len(block)
            if stamp(os.fstat(f.fileno())) != version:
                raise ValueError()
        digest = sha.hexdigest()
    source = label(path, root, digest, before.st_size)
    artist, _, title = path.stem.partition(" - ")
    if not title:
        artist, title = "", path.stem
    return version, dict(id=digest, source=source, artist=artist.strip()[:128],
                         title=title.strip()[:192] or "Track", ext=path.suffix[1:].lower(),
                         bytes=before.st_size)


class Library:
    def __init__(self, root):
        self.root = root
        self.cache = {}
        self.snapshot = (b'{"version":1,"tracks":[]}', {})

    def scan(self):
        cache, files, tracks = {}, {}, []
        for folder, dirs, names in os.walk(self.root, followlinks=False):
            root = Path(folder)
            safe = []
            for name in sorted(dirs):
                try:
                    if not name.startswith(".") and not getattr(
                            check(root / name).lstat(), "st_file_attributes", 0) & 2:
                        safe.append(name)
                except (OSError, ValueError):
                    pass
            dirs[:] = safe
            for name in sorted(names):
                path = root / name
                if name.startswith(".") or path.suffix[1:].lower() not in EXT:
                    continue
                try:
                    version, row = inspect_file(path, self.root, self.cache.get(path))
                except (OSError, ValueError):
                    continue
                if row["id"] in files:
                    continue
                cache[path] = version, row
                files[row["id"]] = (path, version, row["ext"])
                tracks.append(row)
                if len(files) >= MAX_SONGS:
                    break
            if len(files) >= MAX_SONGS:
                break
        self.cache = cache
        self.snapshot = (json.dumps(dict(version=1, tracks=tracks),
                                    separators=(",", ":")).encode(), files)

    def audio(self, route):
        match = re.fullmatch(r"/v1/audio/([a-f0-9]{64})\.([a-z0-9]{2,4})", route)
        result = self.snapshot[1].get(match[1]) if match else None
        if not result or result[2] != match[2]:
            return None
        path, version, _ = result
        try:
            if stamp(regular(path, LIMIT)) != version:
                return None
            stream = path.open("rb")
            if stamp(os.fstat(stream.fileno())) == version:
                return stream, version[2]
            stream.close()
        except (OSError, ValueError):
            pass
        return None


class Attempts:
    def __init__(self):
        self.failed = {}
        self.lock = threading.Lock()

    def authorize(self, peer, given, expected):
        with self.lock:
            now = time.monotonic()
            self.failed = {ip: v for ip, v in self.failed.items() if now - v[0] < 60}
            since, count = self.failed.get(peer, (now, 0))
            if count >= 8 or sum(v[1] for v in self.failed.values()) >= 64:
                return 429
            if not hmac.compare_digest(given, expected):
                self.failed[peer] = since, count + 1
                return 401
            return 200


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send_error(self, code, *args, **kwargs):
        self.reply(code)

    def reply(self, code, body=b"", mime="application/octet-stream", length=None):
        self.close_connection = True
        self.send_response_only(code)
        self.send_header("Connection", "close")
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body) if length is None else length))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.end_headers()
        if body:
            self.wfile.write(body)

    def do_GET(self):
        server = self.server
        if self.headers.get_all("Host") != [server.host]:
            return self.reply(400)
        if server.public:
            if self.path == "/v1/ca.der":
                return self.reply(200, server.der, "application/pkix-cert")
            return self.reply(404)
        values = self.headers.get_all("Authorization", [])
        given = values[0].encode("latin-1") if len(values) == 1 else b""
        code = server.attempts.authorize(self.client_address[0], given, server.auth)
        if code != 200:
            return self.reply(code)
        if self.path == "/v1/library":
            return self.reply(200, server.library.snapshot[0], "application/json; charset=utf-8")
        item = server.library.audio(self.path)
        if not item:
            return self.reply(404)
        stream, remaining = item
        with stream:
            self.reply(200, length=remaining)
            while remaining:
                block = stream.read(min(256 * 1024, remaining))
                if not block:
                    break
                self.wfile.write(block)
                remaining -= len(block)


class Listener(ThreadingHTTPServer):
    allow_reuse_address = False
    # Bind the numeric address directly, avoiding HTTPServer's reverse DNS.
    server_bind = TCPServer.server_bind

    def __init__(self, ip, public, identity_data, library):
        self.public = public
        self.der, self.auth, self.context = identity_data
        self.library = library
        self.attempts = Attempts()
        self.slots = threading.BoundedSemaphore(12)
        port = 18742 if public else 18743
        self.host = f"{local_ip(str(ip))}:{port}"
        super().__init__((str(ip), port), Handler)

    def process_request(self, request, client):
        try:
            local_ip(client[0])
        except ValueError:
            request.close()
            return
        if not self.slots.acquire(False):
            request.close()
            return
        try:
            request.settimeout(20)
            if not self.public:
                request = self.context.wrap_socket(request, server_side=True,
                                                   do_handshake_on_connect=False)
            super().process_request(request, client)
        except Exception:
            self.slots.release()
            request.close()

    def process_request_thread(self, request, client):
        try:
            super().process_request_thread(request, client)
        finally:
            self.slots.release()

    def handle_error(self, *args):
        # Never log request data or credentials.
        pass


def prepare(base, root):
    check(base)
    check(root)
    # Resolve Windows short-name aliases before the containment check.
    base, root = base.resolve(), root.resolve()
    if not root.is_dir() or base == root or root in base.parents or base in root.parents:
        raise ValueError("Choose a separate private settings directory outside the library")
    base.mkdir(mode=0o700, parents=True, exist_ok=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", type=Path, required=True)
    parser.add_argument("--library", type=Path, required=True)
    parser.add_argument("--ip", type=local_ip, required=True)
    parser.add_argument("--notify-ready", action="store_true")
    args = parser.parse_args()
    prepare(args.base, args.library)
    data = identity(args.base, args.ip)
    library = Library(args.library)
    with Listener(args.ip, True, data, library) as ca, Listener(args.ip, False, data, library) as api:
        threading.Thread(target=ca.serve_forever, daemon=True).start()
        threading.Thread(target=api.serve_forever, daemon=True).start()
        refresh = time.monotonic() + 30 * 86400
        while True:
            library.scan()
            if args.notify_ready:
                print("READY", flush=True)
                args.notify_ready = False
            if time.monotonic() >= refresh:
                api.context = identity(args.base, args.ip)[2]
                refresh = time.monotonic() + 30 * 86400
            time.sleep(45)


if __name__ == "__main__":
    main()
