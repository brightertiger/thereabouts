# Accuracy and speed

Scores `geocode` and `plate` on frozen sets against the published world packs, and
times opening the core pack and the slowest known `standardize` inputs. `eval` at the
root of the repository is a link to `examples/ground-truth`. The result
is [`docs/clients/accuracy.md`](../../../docs/clients/accuracy.md).

| File | What it is |
| --- | --- |
| `geocode.csv` | 4,000 queries: four sets, each 500 cities of 100,000 people or more and 500 others |
| `plates.csv` | 127 labelled plates from `../plate_country`, 28 of them holdout |
| `source.json` | the seed and the SHA-256 of the two dataset zips behind `geocode.csv` |
| `draw.py` | how the sets were drawn; the same zips give the same bytes |
| `run.py` | scores and times, writes `results.json` and every answer |
| `render.py` | turns `results.json` into the page |

The sets were drawn and committed before any world pack was scored. Do not redraw
or edit them because of a result. A new draw needs a new seed.

## Run

`.github/workflows/accuracy.yml` runs everything on a GitHub runner, because the
world core pack is about 3 GB unpacked. It builds the client from the branch and
uploads `results.json`, `accuracy.md` and `answers.csv`. To publish a run, copy its
`results.json` here and render the page:

~~~sh
python eval/accuracy/render.py
~~~

On the sample packs, to check the harness (the scores mean nothing there):

~~~sh
P=tests/fixtures/packs
uv run python eval/accuracy/run.py --out /tmp/accuracy --repeats 2 \
  --pack core=$P/core-sample --pack plates=$P/plates-sample --pack postal=$P/postal-sample
~~~
