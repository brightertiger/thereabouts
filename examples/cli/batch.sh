#!/usr/bin/env bash
# Run the sample inputs in examples/data through the CLI.
#
# Needs: thereabouts data install core postal airports ip locode phone plates
# Run:   bash examples/cli/batch.sh [DATA_DIR]
# Set THEREABOUTS to run a different launcher, e.g. THEREABOUTS="npx thereabouts".
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DATA="$HERE/../data"
read -r -a CMD <<< "${THEREABOUTS:-thereabouts}"
if [ $# -ge 1 ]; then CMD+=(--data-dir "$1"); fi

# Every lookup verb reads a CSV or NDJSON file. The CSV needs a header. Input columns pass
# through, then result columns are appended with the prefix thereabouts_
# (thereabouts_status, thereabouts_city.name, ...). Exit status 5 means some rows were
# invalid; the rest were still processed.

# 1. Reverse takes the file as its value and finds lat/lon (or latitude/longitude, lng).
echo "== reverse: city_points.csv to CSV with selected result columns =="
"${CMD[@]}" reverse "$DATA/city_points.csv" --csv --fields status,city.name,country.code,match |
  head -n 6
echo "... (47 rows in total; expected_city and thereabouts_city.name should agree)"

echo
echo "== reverse: the same file as NDJSON, one object per row, through stdin =="
"${CMD[@]}" reverse - --format ndjson --fields status,city.name,country.code < "$DATA/city_points.csv" |
  head -n 3

# 2. The other verbs name the file with --input, and context columns with --country-col etc.
#    A main column with another name needs its own flag, e.g. --code-col zip.
PLACE=(--csv --fields status,city.name,country.code)
echo
echo "== postal: postal.csv =="
"${CMD[@]}" postal --input "$DATA/postal.csv" --country-col country "${PLACE[@]}"

echo
echo "== airport: airports.csv =="
"${CMD[@]}" airport --input "$DATA/airports.csv" --scheme-col scheme "${PLACE[@]}"

echo
echo "== locode: locode.csv =="
"${CMD[@]}" locode --input "$DATA/locode.csv" "${PLACE[@]}"

echo
echo "== phone: phone.csv =="
"${CMD[@]}" phone --input "$DATA/phone.csv" --csv --fields status,country.code

echo
echo "== ip: ip.csv =="
"${CMD[@]}" ip --input "$DATA/ip.csv" --csv --fields status,country.code

echo
echo "== plate: plates.csv (no country given, so some rows are ambiguous) =="
"${CMD[@]}" plate --input "$DATA/plates.csv" --csv --fields status,country.code
