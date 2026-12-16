"""FR-OS file exchange. This module performs no network requests."""
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import tempfile
import time

EXTENSIONS = ("mp3", "flac", "wav", "wave", "ogg", "oga", "m4a", "mp4", "aac", "aif", "aiff", "caf", "mka")
LIMIT = 512 * 1024 * 1024
SLUG = r"[A-Za-z0-9_-]{1,255}"
RESERVED = set(("connect oauth oauth2 authorize login signin logout signup settings "
                "password reset-password redirect search account auth api discover you stream "
                "stations charts groups upload messages notifications library playlists tracks tags "
                "people pages jobs terms legal help premium subscriptions artists for-artists "
                "reset password-reset verify").split())
NON_TRACK = set(("sets albums reposts likes followers following tracks popular-tracks comments "
                 "spotlight station stations recommended playlists private edit").split())


def public(url):
    if not isinstance(url, str):
        return False
    numeric = re.fullmatch(r"https://tidal\.com/track/([1-9][0-9]{0,19})", url)
    if numeric:
        return int(numeric[1]) < 2**64
    match = re.fullmatch(r"https://soundcloud\.com/(" + SLUG + ")/(" + SLUG + ")", url)
    return bool(match and match[1].lower() not in RESERVED
                and match[2].lower() not in NON_TRACK and not match[2].lower().startswith("s-"))


def key(url):
    return hashlib.sha256(url.encode("ascii")).hexdigest()


def check(path):
    """Reject links, including Windows directory junctions, at every level."""
    if not path.is_absolute() or ".." in path.parts:
        raise ValueError("Choose an absolute location")
    for p in (*reversed(path.parents), path):
        try:
            info = p.lstat()
        except FileNotFoundError:
            continue
        if stat.S_ISLNK(info.st_mode) or getattr(info, "st_reparse_tag", 0) & 0x20000000:
            raise ValueError("Links are not allowed")
    return path


def regular(path):
    info = check(path).lstat()
    if not stat.S_ISREG(info.st_mode):
        raise ValueError("Expected a regular file")
    return info


def small(path):
    if regular(path).st_size > 4096:
        raise ValueError("Metadata too large")
    with path.open("rb") as f:
        data = f.read(4097)
    if len(data) > 4096:
        raise ValueError("Metadata too large")
    return data.decode("utf-8-sig")


def unique(pairs):
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("Duplicate key")
    return d


def request(path):
    if not re.fullmatch(r"[a-f0-9]{64}\.json", path.name):
        raise ValueError("Invalid request filename")
    obj = json.loads(small(path), object_pairs_hook=unique)
    if (not isinstance(obj, dict) or set(obj) - {"version", "id", "url", "created"}
            or type(obj.get("version")) is not int or obj["version"] != 1
            or ("created" in obj and type(obj["created"]) not in (str, int))
            or obj.get("id") != path.stem or not public(obj.get("url"))
            or key(obj["url"]) != path.stem):
        raise ValueError("Invalid request")
    return obj["url"]


def atomic(path, writer, *, replace=False):
    """Stage on the same volume, publish only after the file is closed."""
    check(path)
    fd, name = tempfile.mkstemp(dir=path.parent, prefix=".fr-", suffix=".part")
    try:
        with os.fdopen(fd, "wb") as f:
            writer(f)
            f.flush()
            os.fsync(f.fileno())
        check(path)
        if replace:
            os.replace(name, path)
        elif os.name == "nt":
            os.rename(name, path)  # Windows refuses an existing destination.
        else:
            os.link(name, path)  # atomic create without replacement on POSIX
    finally:
        Path(name).unlink(missing_ok=True)


def write_json(path, data):
    blob = json.dumps(data, ensure_ascii=True, allow_nan=False).encode()
    atomic(path, lambda f: f.write(blob), replace=True)


def sidecar(path):
    text = small(path).strip()
    if public(text):
        return text
    # Read only the URL field. Never invoke a Windows shortcut.
    urls = [line[4:].strip() for line in text.splitlines() if line[:4].lower() == "url="]
    if len(urls) == 1 and public(urls[0]):
        return urls[0]


def index_library(library):
    matches = {}
    for folder, dirs, files in os.walk(check(library), followlinks=False):
        root = Path(folder)
        safe = []
        for d in dirs:
            try:
                check(root / d)
                safe.append(d)
            except (OSError, ValueError):
                pass
        dirs[:] = safe
        audio = {}
        for name in files:
            source = root / name
            if source.suffix[1:].lower() in EXTENSIONS:
                for token in (name, source.stem):
                    audio.setdefault(os.path.normcase(token), set()).add(source)
        for name in files:
            if not name.lower().endswith(".url"):
                continue
            try:
                url = sidecar(root / name)
            except (OSError, ValueError):
                continue
            if not url:
                continue
            base = os.path.normcase(name[:-4])
            matches.setdefault(key(url), set()).update(audio.get(base, ()))
    # Ambiguous matches require a manual selection.
    return {k: next(iter(v)) for k, v in matches.items() if len(v) == 1}


def copy_hash(path, output=None):
    before = regular(path)
    if not 0 < before.st_size <= LIMIT:
        raise ValueError("Invalid size")
    digest = hashlib.sha256()
    count = 0
    with path.open("rb") as f:
        while True:
            block = f.read(1024 * 1024)
            if not block:
                break
            count += len(block)
            if count > LIMIT:
                raise ValueError("File too large")
            digest.update(block)
            if output is not None:
                output.write(block)
    after = regular(path)
    if (count != before.st_size or count != after.st_size
            or before.st_mtime_ns != after.st_mtime_ns or not os.path.samestat(before, after)):
        raise ValueError("File changed during copy")
    return count, digest.hexdigest()


def separate(a, b):
    if a == b or a in b.parents or b in a.parents:
        raise ValueError("Use separate folders for the exchange, library and private settings")


class Bridge:
    def __init__(self, exchange, library, private, authorized=False):
        self.root = check(exchange)
        self.library = check(library)
        separate(exchange, library)
        separate(exchange, private)
        self.private = check(private) / key_path(exchange)
        self.private.mkdir(exist_ok=True, parents=True)
        self.requests, self.audio, self.status = (exchange / n for n in ("Requests", "Audio", "Status"))
        for folder in (self.requests, self.audio, self.status):
            check(folder).mkdir(exist_ok=True)
        self.catalog = None
        self.failed = set()
        if authorized:
            from authorized import Catalog
            self.catalog = Catalog(private, library)
        self.known = {}
        self.index = {}
        self.next_scan = 0

    def save(self, ident, state, **fields):
        path = self.status / (ident + ".json")
        obj = dict(version=1, id=ident, state=state, **fields)
        try:
            if json.loads(small(path)) == obj:
                return
        except (FileNotFoundError, json.JSONDecodeError):
            pass
        write_json(path, obj)

    def associate(self, ident, source):
        if not re.fullmatch(r"[a-f0-9]{64}", ident):
            raise ValueError("Invalid request")
        request(self.requests / (ident + ".json"))
        self.validate(source)
        write_json(self.private / (ident + ".json"), {"source": str(source)})
        self.known.pop(ident, None)

    def validate(self, source):
        separate(self.root, source)
        if source.suffix[1:].lower() not in EXTENSIONS or not 0 < regular(source).st_size <= LIMIT:
            raise ValueError("Invalid audio")

    def publish(self, ident, source):
        self.validate(source)
        ext = source.suffix[1:].lower()
        dest = self.audio / (ident + "." + ext)
        # A retry may find a complete file from a crash before ready status.
        # Never overwrite it or silently accept different music.
        self.save(ident, "copying")
        result = []

        def write(f):
            result.extend(copy_hash(source, f))

        if check(dest).exists():
            result = copy_hash(source)
            if copy_hash(dest) != result:
                raise ValueError("Existing audio differs")
        else:
            atomic(dest, write)
        size, digest = result
        title = "".join(c for c in source.stem if c.isprintable() and c not in "/\\")[:120]
        if title == ident or re.search(r"(?i)token|password|secret|https?|[?=@#]", title):
            title = "Track"
        self.save(ident, "ready", title=title or "Track", ext=ext, bytes=size, sha256=digest)
        self.known[ident] = (dest, size)

    def poll(self):
        if time.monotonic() >= self.next_scan:
            self.index = index_library(self.library)
            self.next_scan = time.monotonic() + 30
        rows = []
        for path in sorted(check(self.requests).glob("*.json")):
            try:
                url = request(path)
            except (OSError, ValueError, RecursionError):
                continue
            ident = path.stem
            try:
                done = self.known.get(ident)
                if (done and check(done[0]).exists() and regular(done[0]).st_size == done[1]
                        and check(self.status / path.name).is_file()):
                    continue
                # Reconcile an earlier successful run once, using a full hash.
                status = self.status / path.name
                if check(status).is_file():
                    saved = json.loads(small(status))
                    if (isinstance(saved, dict) and saved.get("id") == ident and saved.get("version") == 1
                            and saved.get("state") == "ready" and saved.get("ext") in EXTENSIONS):
                        dest = self.audio / (ident + "." + saved["ext"])
                        if check(dest).exists() and copy_hash(dest) == (saved.get("bytes"), saved.get("sha256")):
                            self.known[ident] = (dest, saved["bytes"])
                            continue
                mapping = self.private / path.name
                source = (Path(json.loads(small(mapping))["source"]) if check(mapping).exists()
                          else self.index.get(ident))
                if source is None and self.catalog and ident in self.catalog.entries:
                    if ident in self.failed:
                        rows.append((ident, url, "Error"))
                        continue
                    self.save(ident, "copying")
                    self.failed.add(ident)
                    source = self.catalog.deliver(ident)
                    self.associate(ident, source)
                    self.failed.discard(ident)
                if source is None:
                    self.save(ident, "queued")
                    rows.append((ident, url, "Queued"))
                else:
                    self.publish(ident, source)
            except (OSError, ValueError, TypeError, KeyError, RecursionError):
                try:
                    self.save(ident, "error")
                except (OSError, ValueError, RecursionError):
                    pass
                rows.append((ident, url, "Error"))
        return rows


def key_path(path):
    return hashlib.sha256(os.fsencode(str(path))).hexdigest()
