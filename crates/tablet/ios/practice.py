"""Render a compact set from FR-OS's original synthesizer into the build cache."""
from pathlib import Path
import sys

root = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(root / "fros"))
from fixtures import TRACKS, prepare

destination = Path(sys.argv[1])
destination.mkdir(parents=True, exist_ok=True)
for track in TRACKS:
    prepare(destination, *track)
for number, line in enumerate((root / "fros/practice.tsv").read_text().splitlines()[:2], 3):
    title, bpm, tonic, _ = line.split("\t")
    changes = (0, -4, -2, 3) if number == 3 else (0, 3, -4, -2)
    prepare(destination, f"{number:02} - {title}.wav", int(bpm), int(tonic), changes)
