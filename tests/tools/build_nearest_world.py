"""Build and accept the nearest pack from a published release's three tables.

The `data-nearest` workflow downloads the release's `index.json`,
`dataset-manifest.json`, `manifest.json`, `DATA_LICENSES.md` and the
`airports`, `canonical_cities` and `postal_codes` table zips into A, then:

    python -m tests.tools.build_nearest_world --assets A --version 2026.10 --work W

Every download is checked by size and SHA-256 against `dataset-manifest.json`
(itself checked against `index.json`), each zip is listed by the clients' Rust
reader and its members are checked again after extraction. The pack is written
with the same writer options the packs stage uses, accepted by
`pipeline.release.acceptance` and archived as the stage archives it. W/out
receives what the workflow uploads: the archive, its `.sha256`, the acceptance
report, the version index entry and `nearest-stats.json`. Nothing is published.
"""

import argparse
import json
import shutil
import zipfile
from pathlib import Path
from typing import Any

from pipeline.config import load
from pipeline.release import acceptance, bundle, client
from pipeline.release.nearest import TABLES
from pipeline.runtime.jsonio import sha256_file
from pipeline.runtime.paths import located
from pipeline.runtime.resources import ResourceGuard

FAMILY = "nearest"
INDEX = "index.json"
DOCUMENTS = ("manifest.json", "DATA_LICENSES.md")
Row = dict[str, Any]


def checked(path: Path, size: int, sha256: str) -> Path:
    if not path.is_file():
        raise ValueError(f"Missing download: {path.name}")
    if path.stat().st_size != size or sha256_file(path) != sha256:
        raise ValueError(f"Download differs from the release manifest: {path.name}")
    return path


def transport_manifest(assets: Path, version: str) -> Row:
    """`dataset-manifest.json`, checked against the release's `index.json` entry.

    The index is the anchor of the hash chain, so a missing index, version or
    dataset record stops the build.
    """
    core = bundle.transport()
    path = assets / str(core.DATASET_MANIFEST)
    index_path = assets / INDEX
    if not index_path.is_file():
        raise ValueError(f"The release has no {INDEX}; nothing anchors the downloads")
    listed = json.loads(index_path.read_text()).get("datasets", {}).get(version)
    entry = (listed or {}).get("dataset")
    if not isinstance(entry, dict):
        raise ValueError(f"{INDEX} lists no dataset manifest for {version}")
    checked(path, entry["size"], entry["sha256"])
    manifest: Row = json.loads(path.read_text())
    if manifest.get("format") != core.DATASET_MANIFEST_FORMAT:
        raise ValueError("Unsupported dataset-manifest.json format")
    if manifest.get("version") != version:
        raise ValueError(f"dataset-manifest.json is for {manifest.get('version')}")
    return manifest


def unpack(assets: Path, manifest: Row, dataset: Path) -> None:
    """Restore manifest.json, DATA_LICENSES.md and the three tables, all checked."""
    dataset.mkdir(parents=True, exist_ok=True)
    files = {record["path"]: record for record in manifest["files"]}
    for name in DOCUMENTS:
        record = files[name]
        source = checked(assets / name, record["size"], record["sha256"])
        shutil.copyfile(source, dataset / name)
    wanted = set(TABLES.values())
    archives = [a for a in manifest["archives"] if a["table"] in wanted]
    if {a["table"] for a in archives} != wanted:
        raise ValueError("dataset-manifest.json lacks a nearest input table")
    for archive in archives:
        path = checked(assets / archive["name"], archive["size"], archive["sha256"])
        expected = [(m["path"], m["size"], m["sha256"]) for m in archive["files"]]
        listed = bundle.transport().inspect_zip(str(path))["files"]
        if [(m["path"], m["size"], m["sha256"]) for m in listed] != expected:
            raise ValueError(f"Zip differs from dataset-manifest.json: {path.name}")
        with zipfile.ZipFile(path) as stored:
            for member in archive["files"]:
                target = located(dataset, member["path"])
                target.parent.mkdir(parents=True, exist_ok=True)
                with stored.open(member["path"]) as data, target.open("wb") as out:
                    shutil.copyfileobj(data, out, 1 << 20)
                checked(target, member["size"], member["sha256"])
    table_files = json.loads((dataset / "manifest.json").read_text())
    records = {record["path"]: record for record in table_files["files"]}
    for table in table_files["tables"]:
        if table["kind"] in wanted:
            record = records[table["path"]]
            checked(located(dataset, table["path"]), record["size"], record["sha256"])


def build(dataset: Path, packs: Path, version: str) -> Row:
    """Write, accept and archive the pack; return the stats the workflow uploads."""
    manifest = json.loads((dataset / "manifest.json").read_text())
    options = client.options(dataset, FAMILY, version, manifest)
    output = packs / FAMILY
    written = client.binding()(str(dataset), FAMILY, str(output), options)
    config = load()
    report = acceptance.accept(
        dataset, packs, FAMILY, version, config.release.acceptance
    )
    archive = bundle.archive(output, ResourceGuard(packs, config.resources))
    index = bundle.index(packs, version, [FAMILY])
    entry = json.loads(index.read_text())["datasets"][version]["packs"][FAMILY]
    checks = json.loads(report.read_text())["checks"]
    return {
        "family": FAMILY,
        "data_version": version,
        "rows": written[FAMILY]["rows"],
        # The postal layer holds one row per point; codes sharing it are grouped.
        "postal_points": written[FAMILY]["rows"]["postal"],
        "postal_codes": written[FAMILY]["postal_codes"],
        "files": len(written["files"]) + 1,
        "bytes_packed": archive.stat().st_size,
        "bytes_unpacked": sum(r["size"] for r in bundle.members(output)),
        "archive_unpacked_size": entry["unpacked_size"],
        "sha256": entry["sha256"],
        "format_minor": entry["format_minor"],
        "acceptance": {
            name: {"applicable": c["applicable"], "agreed": c["agreed"]}
            for name, c in checks.items()
        },
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--work", type=Path, required=True)
    args = parser.parse_args()
    dataset = args.work / "dataset" / args.version
    packs = args.work / "packs" / args.version
    out = args.work / "out"
    unpack(args.assets, transport_manifest(args.assets, args.version), dataset)
    stats = build(dataset, packs, args.version)
    out.mkdir(parents=True, exist_ok=True)
    name = f"{FAMILY}{bundle.transport().ARCHIVE_SUFFIX}"
    shutil.copyfile(packs / name, out / name)
    (out / f"{name}.sha256").write_text(f"{stats['sha256']}  {name}\n")
    shutil.copyfile(
        packs / "acceptance" / f"{FAMILY}.json", out / f"acceptance-{FAMILY}.json"
    )
    shutil.copyfile(packs / INDEX, out / f"index-{FAMILY}.json")
    (out / f"{FAMILY}-stats.json").write_text(json.dumps(stats, indent=2) + "\n")
    print(json.dumps(stats, indent=2))


if __name__ == "__main__":
    main()
