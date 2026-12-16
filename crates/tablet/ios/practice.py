"""Render FR-OS practice audio, its exact grids and any matching waveforms."""
import hashlib
import json
from pathlib import Path
import shutil
import sys

here = Path(__file__).resolve().parent
root = here.parents[2]
sys.path.insert(0, str(root / "fros"))
from fixtures import TRACKS, prepare

cache, bundle = map(Path, sys.argv[1:])
cache.mkdir(parents=True, exist_ok=True)
bundle.mkdir(parents=True, exist_ok=True)
tracks = list(TRACKS)
for number, line in enumerate((root / "fros/practice.tsv").read_text().splitlines()[:2], 3):
    title, bpm, tonic, _ = line.split("\t")
    changes = (0, -4, -2, 3) if number == 3 else (0, 3, -4, -2)
    tracks.append((f"{number:02} - {title}.wav", int(bpm), int(tonic), changes))

notes = "C C# D D# E F F# G G# A A# B".split()
metadata = {}
for name, bpm, tonic, changes in tracks:
    prepare(cache, name, bpm, tonic, changes)
    source = cache / name
    shutil.copyfile(source, bundle / name)
    metadata[name] = [bpm, notes[tonic % 12] + "m"]
    digest = hashlib.sha256(source.read_bytes()).hexdigest()
    analysis = here / "analysis" / (digest + ".analysis")
    target = (bundle / name).with_suffix(".analysis")
    if analysis.exists():
        shutil.copyfile(analysis, target)
    else:
        # A new synth or different platform math is fine. Analyze on load.
        target.unlink(missing_ok=True)
(bundle / "tracks.json").write_text(json.dumps(metadata, indent=2) + "\n")
