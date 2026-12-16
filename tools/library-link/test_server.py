"""Offline Library Link tests. No listeners and no external files."""
import hashlib
import io
import json
from pathlib import Path
import ssl
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import wave

import server


class Link(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        parent = Path(temp.name).resolve()
        self.root = parent / "Music"
        self.root.mkdir()
        self.base = parent / "Settings"
        server.prepare(self.base, self.root)
        self.track = self.root / "Atlas - Echo.WAV"
        with wave.open(str(self.track), "wb") as f:
            f.setparams((1, 2, 48000, 0, "NONE", ""))
            f.writeframes(b"\x01\x10" * 40000)
        self.body = self.track.read_bytes()
        self.digest = hashlib.sha256(self.body).hexdigest()
        self.library = server.Library(self.root)
        self.library.scan()
        self.auth = b"Bearer 01234567"
        self.limits = server.Attempts()

    def rows(self):
        self.library.scan()
        return json.loads(self.library.snapshot[0])["tracks"]

    def fetch(self, path, public=False, auth=True):
        host = "192.168.4.23:" + ("18742" if public else "18743")
        handler = object.__new__(server.Handler)
        handler.server = SimpleNamespace(host=host, public=public, der=b"DER", auth=self.auth,
                                         library=self.library, attempts=self.limits)
        handler.client_address = ("192.168.4.2", 123)
        header = b"Authorization: " + self.auth + b"\r\n" if auth else b""
        handler.rfile = io.BytesIO(f"GET {path} HTTP/1.1\r\nHost: {host}\r\n".encode()
                                  + header + b"\r\n")
        handler.wfile = io.BytesIO()
        handler.handle_one_request()
        h, body = handler.wfile.getvalue().split(b"\r\n\r\n", 1)
        self.assertIn(b"Cache-Control: no-store", h)
        self.assertIn(f"Content-Length: {len(body)}".encode(), h)
        return int(h.split()[1]), body

    def test_lan_only(self):
        for ip in ("0.0.0.0", "127.0.0.1", "::", "169.254.3.4", "172.32.0.1", "1.1.1.1"):
            with self.assertRaises(ValueError):
                server.local_ip(ip)
        for ip in ("10.1.2.3", "172.31.31.31", "192.168.4.23"):
            self.assertEqual(str(server.local_ip(ip)), ip)
        with self.assertRaises(ValueError):
            server.prepare(self.root / "Settings", self.root)
        self.assertFalse((self.root / "Settings").exists())

    def test_public_and_private_routes(self):
        self.assertEqual(self.fetch("/v1/ca.der", True, False), (200, b"DER"))
        self.assertEqual(self.fetch("/v1/library", True)[0], 404)
        self.assertEqual(self.fetch("/v1/library", auth=False)[0], 401)
        audio = "/v1/audio/" + self.digest + ".wav"
        self.assertEqual(self.fetch(audio, True)[0], 404)
        self.assertEqual(self.fetch(audio, auth=False)[0], 401)
        self.assertEqual(self.fetch(audio), (200, self.body))
        self.assertEqual(json.loads(self.fetch("/v1/library")[1]), dict(version=1, tracks=[
            dict(id=self.digest, artist="Atlas", title="Echo", source="local", ext="wav",
                 bytes=len(self.body))]))
        for route in (audio + "?key=x", audio + "/..", audio[:-3] + "mp3", "/v1/ca.der",
                      "/v1/audio/../../pair.txt", "/v1/audio/", "/"):
            self.assertEqual(self.fetch(route)[0], 404)
        self.track.write_bytes(b"changed")
        self.assertEqual(self.fetch(audio)[0], 404)

    def test_rate_limit(self):
        with patch("server.time.monotonic", return_value=1):
            for i in range(8):
                self.assertEqual(self.fetch("/v1/library", auth=False)[0], 401)
            self.assertEqual(self.fetch("/v1/library", auth=False)[0], 429)
        with patch("server.time.monotonic", return_value=62):
            self.assertEqual(self.fetch("/v1/library")[0], 200)

    def test_visibility_and_dedup(self):
        for folder in [".hidden", ".lucida"]:
            d = self.root / folder
            d.mkdir()
            (d / "hidden.wav").write_bytes(b"hidden")
        (self.root / ".file.wav").write_bytes(b"file")
        (self.root / "repeat.wav").write_bytes(self.body)
        (self.root / "ignore.json").write_bytes(b"{}")
        try:
            out = self.base / "outside.wav"
            out.write_bytes(b"outside")
            (self.root / "link.wav").symlink_to(out)
            (self.root / "dir").symlink_to(self.base, target_is_directory=True)
        except OSError:
            pass
        self.assertEqual(len(self.rows()), 1)
        (self.root / "repeat.wav").unlink()
        with patch("server.hashlib.sha256", side_effect=AssertionError("rehash")):
            self.assertEqual(self.rows()[0]["id"], self.digest)
        d = self.root / "SoundCloud"
        d.mkdir()
        self.track.rename(d / self.track.name)
        self.assertEqual(self.rows()[0]["source"], "soundcloud")

    def test_verified_sources(self):
        folder = self.root / ".lucida"
        folder.mkdir()
        for file, values, source in [
            (folder / (self.track.name + ".json"), dict(track_id="123", size=len(self.body)), "tidal"),
            (self.track.with_suffix(".WAV.source.json"), dict(soundcloud_id=123, bytes=len(self.body)), "soundcloud")
        ]:
            file.write_text(json.dumps(dict(values, sha256="0" * 64)))
            self.assertEqual(self.rows()[0]["source"], "local")
            file.write_text(json.dumps(dict(values, sha256=self.digest)))
            self.assertEqual(self.rows()[0]["source"], source)
            file.unlink()

    def test_identity(self):
        from cryptography import x509
        from cryptography.x509.oid import ExtendedKeyUsageOID
        ip = server.local_ip("192.168.4.23")
        der, token, ctx = server.identity(self.base, ip)
        pair = (self.base / "pair.txt").read_text()
        self.assertRegex(pair, "^[0-9a-f]{16}$")
        self.assertEqual(pair[:8], hashlib.sha256(der).hexdigest()[:8])
        self.assertEqual(token, ("Bearer " + pair[8:]).encode())
        self.assertEqual(ctx.minimum_version, ssl.TLSVersion.TLSv1_2)
        for addr in (ip, server.local_ip("10.4.3.2")):
            self.assertEqual(server.identity(self.base, addr)[:2], (der, token))
            leaf = x509.load_pem_x509_certificate((self.base / "server.pem").read_bytes())
            ca = x509.load_der_x509_certificate(der)
            leaf.verify_directly_issued_by(ca)
            ext = leaf.extensions.get_extension_for_class
            self.assertIn(addr, ext(x509.SubjectAlternativeName).value.get_values_for_type(x509.IPAddress))
            self.assertIn(ExtendedKeyUsageOID.SERVER_AUTH, ext(x509.ExtendedKeyUsage).value)
            self.assertLess((leaf.not_valid_after_utc - leaf.not_valid_before_utc).days, 180)


if __name__ == "__main__":
    unittest.main()
