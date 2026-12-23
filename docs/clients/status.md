# Client status: 0.3.3

The current client version is 0.3.3, released on 16 December 2026 on
[PyPI](https://pypi.org/project/thereabouts/) and
[npm](https://www.npmjs.com/package/thereabouts). The current data version is
2026.10, published on 11 October 2026; there is no fixed schedule for the next
one. Changes per version are in the [changelog](../changelog.md).

## What works where

One Rust core answers every lookup, so the four surfaces give the same results.

| Surface | Lookups |
| --- | --- |
| [Python](python.md) | `reverse`, `from_h3`, `geocode`, `standardize`, `postal`, `airport`, `locode`, `phone`, `ip`, `plate`, `nearest` |
| [Node](node.md) | the same, with `fromH3` |
| [Command line](cli.md) | the same, with `h3`; `reverse` also takes a file |
| [MCP server](mcp.md) | the same, with `h3`, and `describe` for the dataset tables |

Every pack in the [pack table](data-install.md#families) is published for the
whole world in release 2026.10.

## What is tested

CI runs on every push and pull request:

- Python: lint, types, the full suite on Linux with Python 3.12, then a wheel
  build and an install-and-import check with Python 3.11 on Linux (x86_64 and
  aarch64), macOS (Intel and Apple silicon) and Windows (x86_64).
- The Python client, MCP and skill tests again, on the newest NumPy and MCP library.
- Rust: format, clippy, tests and a WebAssembly check of the shared crates.
- Node: build, tests and type checks on Linux with Node 22, 24 and 26.
- Pipeline: its own suite on synthetic inputs.

The same request and result vectors run through Rust, Python, Node and the
command line. Publishing is a manual run on a version tag.

## Known gaps

- The Node client has no automated runs on macOS or Windows.
- Wheels are checked for import on every platform, but the full Python suite runs
  only on Linux.
- Accuracy of `standardize` is in [its guide](standardize.md#accuracy).

## Recorded speed

These figures were recorded with client 0.1.0 on an Apple M2 with 8 GB of
memory, against the small sample packs in the repository. They have not been
repeated for 0.3.3 or on the world packs.

| Python | Result |
| --- | ---: |
| one `reverse`, repeated point, median / p99 | 7.750 / 9.584 µs |
| one `reverse`, random points, median / p99 | 4.584 / 14.291 µs |
| `reverse_columns`, random points | 772,448 per second |

| Node lookup | Median / p99 µs | Batch results/s |
| --- | ---: | ---: |
| reverse | 6.292 / 8.792 | 148,988 |
| postal | 8.750 / 10.959 | 92,101 |
| airport | 8.625 / 10.000 | 109,619 |
| locode | 8.542 / 9.125 | 117,447 |
| phone | 10.458 / 11.083 | 138,728 |
| ip | 8.042 / 8.708 | 124,270 |
| plate | 4.792 / 5.917 | 157,747 |
| geocode | 8.208 / 10.167 | 104,352 |

The full records, with workloads and cache conditions, are in
[tests/benchmarks/measurements](https://github.com/brightertiger/thereabouts/tree/main/tests/benchmarks/measurements).
