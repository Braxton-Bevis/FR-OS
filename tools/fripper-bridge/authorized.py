"""Opt-in, PC-local catalog of authorized original audio. No URLs from the exchange."""
import csv
import http.client
import ipaddress
from pathlib import Path
import re
import socket
import ssl

from bridge import check, regular, public, key, atomic, EXTENSIONS, LIMIT

DENIED = ("tidal.com", "tidal.net", "tidalhifi.com", "tidal-cdn.com", "tidal.link",
          "soundcloud.com", "sndcdn.com", "soundcloud.cloud", "soundcloud.app.goo.gl",
          "apple.com", "mzstatic.com", "spotify.com", "scdn.co", "spotifycdn.com",
          "youtube.com", "youtu.be", "googlevideo.com", "deezer.com", "dzcdn.net",
          "beatport.com", "beatsource.com", "localhost", "local", "internal", "home.arpa")
LABEL = r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?"
DIRECT = re.compile(r"https://((?:" + LABEL + r"\.)+[a-z]{2,63})((?:/[A-Za-z0-9._~-]+)+)")


def _target(value):
    match = DIRECT.fullmatch(value)
    if not match or len(value) > 2048:
        raise ValueError("Only direct HTTPS audio paths are permitted")
    host, path = match.groups()
    if (len(host) > 253 or any(host == d or host.endswith("." + d) for d in DENIED)
            or any(p in (".", "..") for p in path.split("/"))):
        raise ValueError("Unsupported address")
    ext = Path(path).suffix[1:].lower()
    if ext not in EXTENSIONS:
        raise ValueError("Unsupported audio")
    return host, path, ext


def _endpoint(host):
    # Reject mixed public/private answers. Connect to a validated numeric
    # address, keeping the original hostname for certificate and SNI checks.
    answers = socket.getaddrinfo(host, 443, type=socket.SOCK_STREAM)
    if not answers:
        raise ValueError("Host unavailable")
    for answer in answers:
        ip = ipaddress.ip_address(answer[4][0])
        if (not ip.is_global or ip.is_multicast or ip.is_reserved or ip.is_loopback
                or ip.is_link_local or ip.is_unspecified or ip.is_private
                or (ip.version == 6 and (ip not in ipaddress.ip_network("2000::/3")
                    or ip.sixtofour is not None or ip.teredo is not None))):
            raise ValueError("Only public hosts are permitted")
    return answers[0][4][0]


class _Connection(http.client.HTTPSConnection):
    def connect(self):
        raw = socket.create_connection((_endpoint(self.host), 443), timeout=30)
        try:
            self.sock = ssl.create_default_context().wrap_socket(raw, server_hostname=self.host)
        except BaseException:
            raw.close()
            raise


def _audio(ext, header):
    if ext in ("wav", "wave"):
        return header.startswith((b"RIFF", b"RF64")) and header[8:12] == b"WAVE"
    if ext in ("aif", "aiff"):
        return header.startswith(b"FORM") and header[8:12] in (b"AIFF", b"AIFC")
    if ext in ("m4a", "mp4"):
        return header[4:8] == b"ftyp"
    if ext in ("mp3", "aac"):
        return header.startswith(b"ID3") or (len(header) >= 2 and header[0] == 255 and header[1] >= 224)
    magic = {"flac": b"fLaC", "ogg": b"OggS", "oga": b"OggS",
             "caf": b"caff", "mka": b"\x1aE\xdf\xa3"}
    return ext in magic and header.startswith(magic[ext])


def _receive(response, ext, dest):
    mime = (response.getheader("Content-Type") or "").split(";")[0].strip().lower()
    length = response.getheader("Content-Length") or ""
    if (response.status != 200 or response.getheader("Location")
            or response.getheader("Content-Encoding") or response.getheader("Transfer-Encoding")
            or not (mime.startswith("audio/") or mime in ("application/octet-stream", "application/ogg"))
            or not re.fullmatch(r"[0-9]{1,10}", length) or not 12 <= int(length) <= LIMIT):
        raise ValueError("Expected a complete audio file")
    remaining = int(length)
    while remaining:
        chunk = response.read(min(remaining, 1024 * 1024))
        if not chunk or len(chunk) > remaining or (remaining == int(length) and not _audio(ext, chunk)):
            raise ValueError("Invalid audio file")
        dest.write(chunk)
        remaining -= len(chunk)


class Catalog:
    def __init__(self, private, library):
        self.library = library
        self.entries = {}
        config = private / "authorized.csv"
        if regular(config).st_size > 1024 * 1024:
            raise ValueError("Catalog too large")
        with config.open(encoding="utf-8-sig", newline="") as f:
            for row in csv.reader(f, strict=True):
                if not row or row == ["url", "file"]:
                    continue
                if len(row) != 2 or not public(row[0]) or key(row[0]) in self.entries:
                    raise ValueError("Invalid or duplicate catalog entry")
                self.entries[key(row[0])] = _target(row[1])

    def deliver(self, ident):
        # No URL argument. Only IDs explicitly listed by this PC's owner work.
        host, path, ext = self.entries[ident]
        folder = check(self.library / "Authorized")
        folder.mkdir(exist_ok=True)
        dest = check(folder / (ident + "." + ext))
        if dest.exists():
            raise ValueError("Choose the existing file manually")
        connection = _Connection(host, timeout=30)
        try:
            connection.request("GET", path, headers={"Accept-Encoding": "identity"})
            with connection.getresponse() as response:
                atomic(dest, lambda f: _receive(response, ext, f))
        except http.client.HTTPException:
            raise ValueError("Incomplete response") from None
        finally:
            connection.close()
        return dest
