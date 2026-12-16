"""Produce the worked example shown in the preprint's end-to-end figure.

Usage: python figure_example.py [--out PATH]
Runs one address through standardize (with the repostal parser) and one
coordinate in the same city through reverse, and stores both answers as
returned. Needs the core data pack and the repostal package.
"""

import argparse
import json
from importlib import metadata
from pathlib import Path

from thereabouts import Geocoder

REPO = Path(__file__).resolve().parents[2]
DEFAULT_OUT = REPO / "paper" / "results" / "figure_example.json"
TEXT = "12 MG Road, Indiranagar, Bengaluru, Karnataka 560038"
POINT = {"lat": 12.9784, "lon": 77.6408}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    args = parser.parse_args()
    with Geocoder() as geo:
        from_text = geo.standardize(TEXT).to_dict()
        from_point = geo.reverse(**POINT).to_dict()
        from_point_text = geo.standardize(f"{POINT['lat']}, {POINT['lon']}").to_dict()
    example = {
        "versions": {
            "thereabouts": metadata.version("thereabouts"),
            "repostal": metadata.version("repostal"),
        },
        "text": TEXT,
        "point": POINT,
        "standardize_text": from_text,
        "reverse_point": from_point,
        "standardize_point": from_point_text,
    }
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(
        json.dumps(example, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
