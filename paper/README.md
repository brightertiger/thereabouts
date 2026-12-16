# repostal and Thereabouts paper and benchmark

Authors: Ujjwal Singh Rao and Ricky Singh

The preprint is archived on Zenodo under DOI
[10.5281/zenodo.25302722](https://doi.org/10.5281/zenodo.25302722), which always
resolves to the latest version.

This directory holds a preprint that evaluates two offline libraries,
[repostal](https://github.com/brightertiger/repostal) (address parsing) and
Thereabouts (place lookup), and the evidence behind it.

- `preprint/`: the preprint, *Where Is This Place?*, as LaTeX source
  (`main.tex`, `references.bib`) and a built PDF (`main.pdf`). Its tables and
  number macros (`preprint/tables/`) are generated; no result is typed by hand.
- `results/reported.json`: every number the preprint quotes for address
  parsing, `standardize` and cost, with the source repository, file, commit and
  table row it was copied from.
- `benchmark/`: the coordinate benchmark on the City Points reference set: the
  frozen protocol, dated deviations and the results, including per-point
  predictions for both tools.
- `scripts/city_points/`: the code that runs and scores the coordinate
  benchmark. `scripts/tables.py` writes the preprint's tables and macros from
  `reported.json` and the benchmark metrics.

Address parsing, `standardize` and cost are quoted from the two projects'
documentation at repostal commit `899ec9d` and Thereabouts commit `50d3709`.
The per-row outputs behind them were not kept, so they cannot be recomputed
here; `tables.py --check-sources` confirms that each quoted value still appears
in its source file. The coordinate benchmark is the only result recomputed from
saved predictions.

Start with the [preprint PDF](preprint/main.pdf) and the
[protocol](benchmark/protocol.md). From the repository root, rebuild the
tables and macros, then the PDF:

```sh
python paper/scripts/tables.py
cd paper/preprint && tectonic main.tex
```

`tables.py` needs `benchmark/results/city_points/metrics.json`; until the
coordinate benchmark has run, `--allow-missing-city-points` builds a review copy
with those figures marked pending. To check the quoted values against a
repostal checkout:

```sh
python paper/scripts/tables.py --check-sources --repostal ../repostal
```

`python paper/scripts/city_points/score.py --check` recomputes the coordinate
metrics from the saved predictions and fails on any difference. `tables.py` and
`score.py` use the Python standard library only.
