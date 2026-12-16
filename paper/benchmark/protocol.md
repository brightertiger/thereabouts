# Benchmark protocol: coordinates to place (frozen 2026-12-16)

This protocol was written before any scoring run. It covers endpoint 3 of the
preprint (`paper/preprint/main.tex`). Numbers for the other endpoints are quoted
from the published docs of the two libraries and are listed in
`paper/results/reported.json`.

## Question

For a coordinate, does the tool name the right country and the right city?

## Data

`eval/city_points/points.csv`: 120 hand-reviewed points in 20 countries. Groups:
large-city 60, neighbour 24, town 18, rural 18. Split: dev 40, holdout 80.
`eval/city_points/README.md` describes the columns and the sampling.

The set was built by the Thereabouts authors to test the city field of
Thereabouts, and it follows that tool's conventions: a big city is named over
its parts (New Delhi, Westminster, Shinjuku and Brooklyn expect Delhi, London,
Tokyo and New York), and neighbouring towns are kept apart (Howrah, Noida,
Thane, Navi Mumbai, Yokohama and Petaling Jaya are not their larger
neighbours). A tool with a different convention is penalised on those points.
The dev points were available while the city rules were written. The primary
result is therefore the 80 holdout points; dev and all-120 figures are
secondary. Per-group counts are over all 120 points.

## Tools

- Thereabouts: `thereabouts==0.3.3` from PyPI, `Geocoder().reverse(lat=, lon=)`,
  with the `core` data pack of data release 2026.10.
- reverse_geocoder: the PyPI package `reverse_geocoder==1.5.1` (the current
  release), nearest GeoNames city by k-d tree, single process (`mode=1`),
  default bundled data.

## Metrics (same rule for both tools)

- Country correct: the returned ISO 3166-1 alpha-2 code equals `country_code`.
- City correct: the returned city name matches `expected_name` or any of
  `accepted_names` (split on `|`) after Unicode NFKD, dropping combining marks,
  casefolding, and collapsing whitespace and hyphens.
- City none: no city was returned. City wrong: a city was returned and it does
  not match. The three city outcomes add up to the number of points.

Names are compared as returned: no suffix stripping, no enclosing-area matching,
no alias added from any tool's output.

## Timing (secondary, runner-specific)

Median and p99 milliseconds for one lookup, over the 120 points, after the
tool is loaded and after one warm-up pass over the same points, one process,
one point per call. The numbers describe the GitHub Actions runner used and are
not a statement about other machines.

## Rules

Neither tool is tuned, configured or patched on these points. The run is on a
GitHub Actions runner (`.github/workflows/paper-city-points.yml`). Anything
changed after the first scoring run goes in `deviations.md` with a date and the
numbers from before the change.
