"""Synthetic audio only. No GUI, network, music library or credentials."""
import io
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import authorized
import wave

from bridge import Bridge, LIMIT, key, public, request


class Exchange(unittest.TestCase):
    def setUp(self):
        tree = tempfile.TemporaryDirectory()
        self.addCleanup(tree.cleanup)
        root = Path(tree.name).resolve()
        self.args = root / "pair", root / "FRipper", root / "private"
        pair, library, _ = self.args
        pair.mkdir()
        library.mkdir()
        self.b = Bridge(*self.args)
        self.song = library / "Sample.wav"
        with wave.open(str(self.song), "wb") as wav:
            wav.setparams((1, 2, 44100, 0, "NONE", ""))
            wav.writeframes(b"\x00\x10\x00\xf0" * 1024)
        self.url = "https://soundcloud.com/artist/track"
        self.ident = key(self.url)
        self.data = {"version": 1, "id": self.ident, "url": self.url}
        self.req = self.b.requests / (self.ident + ".json")
        self.req.write_text(json.dumps(self.data))
        self.status = self.b.status / self.req.name
        self.out = self.b.audio / (self.ident + ".wav")

    def state(self):
        return json.loads(self.status.read_text())

    def link(self, link, target):
        try:
            link.symlink_to(target, target_is_directory=target.is_dir())
        except OSError:
            self.skipTest("Creating links requires permission on this host")

    def test_manual_and_resume(self):
        self.assertEqual(self.b.poll(), [(self.ident, self.url, "Queued")])
        self.assertEqual(self.state()["state"], "queued")
        self.b.associate(self.ident, self.song)
        self.assertEqual(self.b.poll(), [])
        original = self.song.read_bytes()
        self.assertEqual(self.out.read_bytes(), original)
        self.assertEqual(self.state(), {"version": 1, "id": self.ident, "state": "ready",
            "title": "Sample", "bytes": len(original), "ext": "wav",
            "sha256": hashlib.sha256(original).hexdigest()})
        self.assertNotIn(str(self.song.parent), self.status.read_text())
        stamp = self.out.stat().st_mtime_ns
        self.assertEqual(Bridge(*self.args).poll(), [])
        self.assertEqual(self.out.stat().st_mtime_ns, stamp)
        self.out.unlink()
        self.assertEqual(Bridge(*self.args).poll(), [])
        self.assertEqual(self.out.read_bytes(), original)
        self.assertEqual(self.song.read_bytes(), original)

    def test_canonical_sidecar(self):
        self.song.with_suffix(".url").write_text("[InternetShortcut]\nURL=" + self.url + "\n")
        self.assertEqual(self.b.poll(), [])
        self.assertEqual(self.out.read_bytes(), self.song.read_bytes())

    def test_ambiguous_and_retry(self):
        other = self.song.with_name("Other.wav")
        other.write_bytes(self.song.read_bytes())
        for song in (self.song, other):
            song.with_suffix(".wav.url").write_text(self.url)
        self.assertTrue(self.b.poll())
        self.assertFalse(self.out.exists())
        self.b.associate(self.ident, other)
        with patch("bridge.copy_hash", side_effect=OSError("private diagnostic")):
            self.assertTrue(self.b.poll())
            self.assertEqual(self.state()["state"], "error")
            self.assertNotIn("private", self.status.read_text())
            self.assertEqual(list(self.b.audio.iterdir()), [])
        self.assertEqual(self.b.poll(), [])
        self.assertTrue(self.out.is_file())

    def test_refuses_overwrite(self):
        self.b.associate(self.ident, self.song)
        self.out.write_bytes(b"already here")
        self.assertTrue(self.b.poll())
        self.assertEqual(self.out.read_bytes(), b"already here")
        self.assertEqual(self.state()["state"], "error")

    def test_rejected_requests(self):
        for url in ("https://tidal.com/track/123", self.url):
            self.assertTrue(public(url))
        for url in ("https://on.soundcloud.com/A_3-b", "https://tidal.com/track/0", "https://tidal.com/track/001",
                    "https://tidal.com/track/18446744073709551616", "https://soundcloud.com/dj/private",
                    "https://soundcloud.com/you/likes", "http://tidal.com/track/123", "https://tidal.com/track/12?token=x",
                    "https://tidal.com@localhost/track/12", "https://tidal.com.evil/track/12",
                    "https://on.soundcloud.com/../private", "https://soundcloud.com/login/foo",
                    "https://soundcloud.com/user/s-private", self.url + "/s-private",
                    self.url + "#x", self.url + "%20", self.url + "\n"):
            self.assertFalse(public(url), url)
        for obj in ({"version": True}, {"version": 2}, {"url": self.url + "x"},
                    {"id": "../x"}, {"file": "/tmp/test"}, {"token": "private"}):
            self.req.write_text(json.dumps(dict(self.data, **obj)))
            with self.assertRaises(ValueError):
                request(self.req)
        for text in ("{", "[]" , " " * 4097, '{"version":1,"version":1}'):
            self.req.write_text(text)
            self.assertEqual(self.b.poll(), [])
        self.assertFalse(self.status.exists())

    def test_forbidden_sources(self):
        for p in (self.song.parent / ".." / self.song.parent.name / self.song.name,
                  self.out, self.req, self.song.with_suffix(".opus")):
            with self.assertRaises(ValueError):
                self.b.associate(self.ident, p)
        with patch("bridge.LIMIT", 20):
            with self.assertRaises(ValueError):
                self.b.associate(self.ident, self.song)
        self.assertEqual(LIMIT, 512 * 1024 * 1024)

    def catalog(self, url="https://music.example/download/song.wav"):
        config = self.args[2] / "authorized.csv"
        config.write_text("url,file\n" + self.url + "," + url + "\n")
        return Bridge(*self.args, authorized=True)

    @patch("authorized._Connection")
    def test_opt_in_download(self, conn):
        # Neither a catalog in the sync directory nor an unselected private
        # catalog can trigger a network operation.
        (self.b.root / "authorized.csv").write_text(self.url + ",https://evil.example/file.wav")
        self.catalog()
        self.assertTrue(Bridge(*self.args).poll())
        conn.assert_not_called()
        body = self.song.read_bytes()
        response = conn.return_value.getresponse.return_value.__enter__.return_value
        response.status = 200
        response.getheader.side_effect = {"Content-Length": str(len(body)), "Content-Type": "audio/wav"}.get
        response.read.side_effect = io.BytesIO(body).read
        enabled = self.catalog()
        self.assertEqual(enabled.poll(), [])
        self.assertEqual(enabled.poll(), [])
        conn.assert_called_once_with("music.example", timeout=30)
        self.assertEqual(self.out.read_bytes(), body)
        self.assertEqual((self.args[1] / "Authorized" / self.out.name).read_bytes(), body)
        self.assertNotIn("music.example", self.status.read_text())

    def test_reject_unsafe_catalog(self):
        for link in ("http://host.example/f.wav", "https://user@host.example/f.wav",
                     "https://127.0.0.1/a.wav", "https://a.local/a.wav", "https://a.example/a.txt",
                     "https://soundcloud.com/t.wav", "https://cdn.tidal.com/a.wav",
                     "https://audio.tidal.net/a.wav", "https://on.soundcloud.com/r.wav",
                     "https://tidal.link/a.wav", "https://soundcloud.app.goo.gl/a.wav",
                     "https://cdn.sndcdn.com/a.wav", "https://a.example/t.wav?token=x",
                     "https://a.example/../t.wav", "https://a.example/%2E%2E/t.wav"):
            with self.assertRaises(ValueError, msg=link):
                self.catalog(link)
        for address in ("127.0.0.1", "10.0.0.1", "169.254.169.254", "192.168.1.1", "::1", "fe80::1"):
            with patch("socket.getaddrinfo", return_value=[(0, 0, 0, "", ("8.8.8.8", 443)),
                                                         (0, 0, 0, "", (address, 443))]):
                with self.assertRaises(ValueError):
                    authorized._endpoint("host.example")

    @patch("authorized._Connection")
    def test_bad_responses_leave_no_partial_files(self, conn):
        response = conn.return_value.getresponse.return_value.__enter__.return_value
        body = self.song.read_bytes()
        for status, kind, length, data in (
                (302, "audio/wav", len(body), body), (200, "text/html", len(body), body),
                (200, "audio/wav", 12, b"<html>wrong!"), (200, "audio/wav", LIMIT + 1, body),
                (200, "audio/wav", len(body), body[:-200])):
            response.status = status
            response.getheader.side_effect = {"Content-Length": str(length), "Content-Type": kind}.get
            response.read.side_effect = io.BytesIO(data).read
            active = self.catalog()
            self.assertTrue(active.poll())
            self.assertEqual(self.state()["state"], "error")
            self.assertFalse(self.out.exists())
            self.assertEqual(list((self.args[1] / "Authorized").iterdir()), [])

    def test_request_link(self):
        external = self.song.parent / "request.json"
        self.req.rename(external)
        self.link(self.req, external)
        self.assertEqual(self.b.poll(), [])
        self.assertFalse(self.status.exists())

    def test_source_and_destination_links(self):
        indirect = self.song.parent / "Link.wav"
        self.link(indirect, self.song)
        with self.assertRaises(ValueError):
            self.b.associate(self.ident, indirect)
        self.b.associate(self.ident, self.song)
        self.link(self.out, self.song)
        self.assertTrue(self.b.poll())
        self.assertEqual(self.state()["state"], "error")
        self.out.unlink()
        self.b.audio.rmdir()
        self.link(self.b.audio, self.song.parent)
        self.assertTrue(self.b.poll())
        self.assertFalse((self.song.parent / self.out.name).exists())


if __name__ == "__main__":
    unittest.main()
