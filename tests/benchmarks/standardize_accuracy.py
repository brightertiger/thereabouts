"""Accuracy and speed of `standardize` on labelled address sets.

Input: JSON lines with `id`, `set` ("A" or "B"), `text`, `truth` (`cc`,
`state_code`, `city_id`; truth is `reverse` at the record's point), and for set A
`cc_box`, `form`, `lat`, `lon`. The 2026-12-03 spike's sets were built this way
(`queries.jsonl`, `queries3.jsonl`); they are not committed.

    python -m tests.benchmarks.standardize_accuracy run OUT QUERIES... [--bundle DIR]
    python -m tests.benchmarks.standardize_accuracy score OUT QUERIES... \
        [--extra NAME=FILE]

`run` writes OUT/results_<variant>.jsonl and OUT/timing.json; `score` prints
markdown tables. Scoring is the spike's: country and state over all rows
(unanswered is wrong, ambiguous keeps shared fields); city strict = same id;
city lenient = strict, or the answered city's point reverses to the true city,
or lies within 25 km of the record point (set A) or the expected city (set B);
truly wrong = `matched` with a city that is neither, over all rows; wrong at any
level = truly wrong, or `matched` with the wrong country at any level, or the
wrong state at state level. Set F (`fresh`) is scored like set A.
"""

import argparse
import json
import math
import time
from collections import Counter
from collections.abc import Callable
from pathlib import Path
from typing import Any

from thereabouts import Geocoder
from thereabouts import _linker as rules
from thereabouts.standardize import (
    Options,
    Parser,
    Parts,
    _from_answer,
    _Repostal,
    iso_3166_2,
    link_text,
)

NONLATIN = {"JP", "TW", "KR", "RU", "SA", "EG", "GR", "TH"}
FORMS = ("full", "no_country", "short", "full_nosep", "no_country_nosep", "short_nosep")
Row = dict[str, Any]


def load(paths: list[str]) -> dict[str, Row]:
    rows: dict[str, Row] = {}
    for path in paths:
        with open(path, encoding="utf-8") as f:
            for line in f:
                row = json.loads(line)
                rows[row["id"]] = row
    return rows


def flat(a: rules.Answer) -> Row:
    """The spike's answer shape, which the scorer reads."""
    city = a.place.city if a.status == "matched" and a.place else None
    point = rules.point_of(a.place) if city and a.place else None
    return {
        "status": a.status,
        "level": a.level,
        "cc": a.country,
        "state_code": a.state,
        "city_id": city.id if city else None,
        "city_name": city.name if city else None,
        "city_point": list(point) if point else None,
        "rule": a.rule,
    }


def parse_all(
    bundle: str, rows: dict[str, Row], out: Path
) -> tuple[dict[str, Parts], Row]:
    """Parse every text once (cached in OUT), two threads; time batch and single."""
    cache = out / f"parts_{Path(bundle).name}.jsonl"
    texts = {i: r["text"] for i, r in rows.items()}
    parser = _Repostal(bundle, threads=2)
    timing: Row = {"bundle": bundle}
    parts: dict[str, Parts] = {}
    if cache.exists():
        with open(cache, encoding="utf-8") as f:
            for line in f:
                d = json.loads(line)
                parts[d["id"]] = [tuple(p) for p in d["parts"]]
    else:
        ids = list(texts)
        start = time.perf_counter()
        parsed: list[Parts] = []
        for k in range(0, len(ids), 512):
            parsed += parser.many([texts[i] for i in ids[k : k + 512]])
        timing["parse_batch_ms"] = (time.perf_counter() - start) * 1000 / len(ids)
        parts = dict(zip(ids, parsed, strict=True))
        with open(cache, "w", encoding="utf-8") as f:
            for i in ids:
                f.write(
                    json.dumps({"id": i, "parts": parts[i]}, ensure_ascii=False) + "\n"
                )
    sample = list(texts.values())[::60]
    start = time.perf_counter()
    for t in sample:
        parser(t)
    timing["parse_single_ms"] = (time.perf_counter() - start) * 1000 / len(sample)
    return parts, timing


def fixed(parts: Parts | None) -> Parser | None:
    """A parser that answers with parts already parsed."""
    return None if parts is None else (lambda _text: parts)


def run(args: argparse.Namespace) -> None:
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    rows = load(args.queries)
    g = Geocoder()
    parts: dict[str, Parts] = {}
    timing: Row = {}
    variants: dict[str, tuple[Options, bool]] = {
        "segments": (Options(parser=None), False)
    }
    if args.bundle:
        parts, timing = parse_all(args.bundle, rows, out)
        variants["repostal"] = (Options(parser=None, fallback=False), True)
        variants["repostal+fallback"] = (Options(parser=None, fallback=True), True)
    for name, (opts, parsed) in variants.items():
        for prefer in (None, "population"):
            label = name + ("+population" if prefer else "")
            o = Options(parser=None, fallback=opts.fallback, prefer=prefer)
            total = 0.0
            with open(out / f"results_{label}.jsonl", "w", encoding="utf-8") as f:
                for i, row in rows.items():
                    if prefer and row["set"] != "B":
                        continue
                    p = parts[i] if parsed else None
                    start = time.perf_counter()
                    a, unparsed = link_text(g, row["text"], fixed(p), o, p)
                    _from_answer(a, o, unparsed)
                    ms = (time.perf_counter() - start) * 1000
                    total += ms
                    f.write(
                        json.dumps(
                            {"id": i, "answer": flat(a), "ms": ms}, ensure_ascii=False
                        )
                        + "\n"
                    )
            timing[f"link_ms {label}"] = total / max(
                1, sum(1 for r in rows.values() if not prefer or r["set"] == "B")
            )
            print(label, "done", flush=True)
    (
        out / f"timing{'_' + Path(args.bundle).name if args.bundle else ''}.json"
    ).write_text(json.dumps(timing, indent=1))


# ---- scoring (the spike's round 2 and 3 metrics) ----------------------------------


def km(a: list[float], b: list[float]) -> float:
    la1, lo1, la2, lo2 = map(math.radians, (a[0], a[1], b[0], b[1]))
    h = (
        math.sin((la2 - la1) / 2) ** 2
        + math.cos(la1) * math.cos(la2) * math.sin((lo2 - lo1) / 2) ** 2
    )
    return 12742 * math.asin(math.sqrt(h))


class Scorer:
    def __init__(self, rows: dict[str, Row]) -> None:
        self.rows, self.g, self._rev = rows, Geocoder(), {}  # type: ignore[var-annotated]

    def inside(self, p: list[float], tid: str) -> bool:
        k = tuple(p)
        if k not in self._rev:
            r = self.g.reverse(lat=p[0], lon=p[1])
            self._rev[k] = r.city.id if r.city else None
        return bool(self._rev[k] == tid)

    def judge(self, q: Row, a: Row) -> tuple[bool, bool, bool] | None:
        t = q["truth"]
        if not t["city_id"]:
            return None
        if not a.get("city_id"):
            return (False, False, False)
        if a["city_id"] == t["city_id"]:
            return (True, True, False)
        p = a.get("city_point")
        ref = [q["lat"], q["lon"]] if "lat" in q else t.get("city_point")
        near = p is not None and (
            self.inside(p, t["city_id"]) or (ref is not None and km(p, ref) <= 25)
        )
        return (False, near, a["status"] == "matched" and not near)

    def metrics(self, answers: dict[str, Row], ids: list[str]) -> dict[str, str]:
        ids = [i for i in ids if i in answers]
        n = len(ids)
        c = s = sn = cn = st = le = tw = mw = wa = 0
        for i in ids:
            q, a = self.rows[i], answers[i]
            t = q["truth"]
            c += a["cc"] == t["cc"]
            if t["state_code"]:
                sn += 1
                s += a["state_code"] == t["state_code"]
            j = self.judge(q, a)
            if j:
                cn += 1
                st, le, tw = st + j[0], le + j[1], tw + j[2]
                mw += a["status"] == "matched" and bool(a.get("city_id")) and not j[0]
            wa += self.wrong_any(q, a, j)

        def pct(x: int, d: int) -> str:
            return f"{100 * x / d:.1f}" if d else "-"

        return {
            "n": str(n),
            "country": pct(c, n),
            "state": pct(s, sn),
            "strict": pct(st, cn),
            "lenient": pct(le, cn),
            "wrong": pct(tw, n),
            "wrong_strict": pct(mw, n),
            "wrong_any": pct(wa, n),
        }

    @staticmethod
    def wrong_any(q: Row, a: Row, j: tuple[bool, bool, bool] | None) -> bool:
        """`matched` and wrong at the level it matched: a city neither strict nor
        lenient, a wrong state at state level, a wrong country at any level."""
        if a["status"] != "matched":
            return False
        t = q["truth"]
        if a["level"] == "city" and j:
            return j[2]
        if a["cc"] != t["cc"]:
            return True
        return bool(
            a["level"] == "state"
            and t["state_code"]
            and a["state_code"] != t["state_code"]
        )

    def ids(
        self,
        set_: str,
        *,
        script: str | None = None,
        cc: str | None = None,
        form: str | None = None,
        nosep: bool | None = None,
    ) -> list[str]:
        out = []
        for i, q in self.rows.items():
            if q["set"] != set_:
                continue
            if set_ in ("A", "F"):
                if (
                    script
                    and ("non-Latin" if q["cc_box"] in NONLATIN else "Latin") != script
                ):
                    continue
                if (cc and q["cc_box"] != cc) or (form and q["form"] != form):
                    continue
                if nosep is not None and q["form"].endswith("_nosep") != nosep:
                    continue
            out.append(i)
        return out


def score(args: argparse.Namespace) -> None:
    rows = load(args.queries)
    sc = Scorer(rows)
    runs: dict[str, dict[str, Row]] = {}
    for spec in args.extra or []:
        name, path = spec.split("=", 1)
        runs[name] = {k: v["answer"] for k, v in load([path]).items()}
    for path in sorted(Path(args.out).glob("results_*.jsonl")):
        runs[path.stem.removeprefix("results_")] = {
            k: v["answer"] for k, v in load([str(path)]).items()
        }
    main = [r for r in runs if not r.endswith("+population")]
    head = (
        "| run | n | country | state | city strict | city lenient | truly wrong "
        "| matched, wrong id | wrong at any level |"
    )
    groups: list[tuple[str, Callable[[], list[str]]]] = [
        ("Set A, all six forms", lambda: sc.ids("A")),
        ("Set A, Latin (six forms)", lambda: sc.ids("A", script="Latin")),
        ("Set A, non-Latin (six forms)", lambda: sc.ids("A", script="non-Latin")),
        ("Set A, comma forms", lambda: sc.ids("A", nosep=False)),
        ("Set A, one-line forms", lambda: sc.ids("A", nosep=True)),
        ("Set B", lambda: sc.ids("B")),
        ("Set F (fresh), all six forms", lambda: sc.ids("F")),
        ("Set F, Latin", lambda: sc.ids("F", script="Latin")),
        ("Set F, non-Latin", lambda: sc.ids("F", script="non-Latin")),
    ]
    for title, sel in groups:
        if not sel():
            continue
        print(f"\n#### {title}\n\n{head}\n" + "|---" * 9 + "|")
        names = main + (
            [r for r in runs if r.endswith("+population")] if title == "Set B" else []
        )
        for r in names:
            d = sc.metrics(runs[r], sel())
            print(
                f"| {r} | {d['n']} | {d['country']} | {d['state']} | {d['strict']} | "
                f"{d['lenient']} | {d['wrong']} | {d['wrong_strict']} | "
                f"{d['wrong_any']} |"
            )
    print("\n#### Set A city lenient % / truly wrong % by form\n")
    print("| form | " + " | ".join(main) + " |\n" + "|---" * (len(main) + 1) + "|")
    for f in FORMS:
        cells = [sc.metrics(runs[r], sc.ids("A", form=f)) for r in main]
        print(
            f"| {f} | "
            + " | ".join(f"{d['lenient']} / {d['wrong']}" for d in cells)
            + " |"
        )
    print("\n#### Set A per country (six forms): city lenient % (truly wrong %)\n")
    print("| cc | " + " | ".join(main) + " |\n" + "|---" * (len(main) + 1) + "|")
    for cc in sorted({q["cc_box"] for q in rows.values() if q["set"] == "A"}):
        cells = [sc.metrics(runs[r], sc.ids("A", cc=cc)) for r in main]
        print(
            f"| {cc} | "
            + " | ".join(f"{d['lenient']} ({d['wrong']})" for d in cells)
            + " |"
        )
    for r in main:
        bad = Counter(
            rows[i]["cc_box"]
            for i, a in runs[r].items()
            if rows[i]["set"] == "A" and sc.wrong_any(rows[i], a, sc.judge(rows[i], a))
        )
        print(f"\n{r}: rows wrong at any level by country: {dict(bad.most_common())}")
    iso_coverage(rows)


def iso_coverage(rows: dict[str, Row]) -> None:
    """How many set A states (by truth) get an ISO 3166-2 code, per country."""
    seen: dict[str, dict[str, bool]] = {}
    for q in rows.values():
        t = q["truth"]
        if q["set"] == "A" and t["state_code"]:
            iso = iso_3166_2(t["state_code"], t.get("state_name"), t["cc"])
            seen.setdefault(t["cc"], {})[t["state_code"]] = iso is not None
    print("\n#### ISO 3166-2 for the distinct states of set A\n")
    print("| cc | with code | states | missing |\n|---|---|---|---|")
    total: list[int] = [0, 0]
    for cc, states in sorted(seen.items()):
        n_ok = sum(1 for v in states.values() if v)
        total[0] += n_ok
        total[1] += len(states)
        missing = ", ".join(sorted(k for k, v in states.items() if not v))
        print(f"| {cc} | {n_ok} | {len(states)} | {missing} |")
    print(f"| all | {total[0]} | {total[1]} | |")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("command", choices=["run", "score"])
    ap.add_argument("out")
    ap.add_argument("queries", nargs="+")
    ap.add_argument("--bundle")
    ap.add_argument(
        "--extra", action="append", help="NAME=results.jsonl to score alongside"
    )
    args = ap.parse_args()
    run(args) if args.command == "run" else score(args)


if __name__ == "__main__":
    main()
