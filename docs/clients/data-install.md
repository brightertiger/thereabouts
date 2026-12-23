# Installing data

No client bundles geographic data. You install it once with an explicit
command, and every later lookup reads local files. Python, Node and the native
command line share one installer, one store and one set of rules.

~~~sh
thereabouts data install core postal airports
thereabouts data list
thereabouts info
~~~

Use `npx thereabouts ...` for the Node package. The full command grammar is in
[cli.md](cli.md).

## Families

| Family | Answers |
| --- | --- |
| `core` | reverse, H3 cells, city names, timezones |
| `postal` | postal codes |
| `airports` | airport codes |
| `locode` | UN/LOCODE |
| `phone` | phone calling-code prefixes |
| `ip` | IPv4 and IPv6 addresses |
| `plates` | vehicle plate formats |
| `nearest` | nearest airports, cities and postal codes to a coordinate |
| `timezone` | the IANA timezone at a coordinate, on land or at sea (2.6 MB to download, 18.9 MB unpacked; in release 2026.10, added 2026-12-23; needs a client newer than 0.3.3) |

All installed families share one dataset version. Installing more families at
the active version keeps the others; `data update` moves all of them to a newer
version together (with `data install`, every active family must be named). A
forward family installed with `core` returns canonical city and timezone detail.
`nearest` and `timezone` stand alone: they need no other family and do not read
`core`.

## Sources

By default packs come from this project's GitHub Releases
(`https://github.com/brightertiger/thereabouts/releases/latest/download/`).

| Choice | How |
| --- | --- |
| Another source for one install | `--from DIR_OR_URL` |
| Another source for install, `data list --remote` and `data update` | `THEREABOUTS_RELEASE_URL` |
| A specific dataset version | `--version V` |

A source is a directory, or an HTTP(S) base URL, that holds `index.json` and the
archives it lists. A directory of files downloaded from a GitHub release works
as a source.

The project's releases are public, so no token is needed. To install from a
private copy of the releases, set `THEREABOUTS_RELEASE_TOKEN` (or
`GITHUB_TOKEN`) to a token that can read its contents. The token is sent only to
the GitHub API origin and never across a redirect, and only for GitHub-shaped
release URLs. If GitHub refuses the token (401 or 403), the client names the
variable it came from and downloads from the public URL without it.

## Environment variables

| Variable | Meaning |
| --- | --- |
| `THEREABOUTS_DATA` | data directory; `--data-dir` overrides it |
| `THEREABOUTS_RELEASE_URL` | default release source |
| `THEREABOUTS_RELEASE_TOKEN`, `GITHUB_TOKEN` | read access to a private release repository |
| `THEREABOUTS_GITHUB_API_URL` | alternative API origin for GitHub Enterprise or tests |
| `THEREABOUTS_PYTHON` | Python used by `npx thereabouts mcp` |

## Store layout

The data directory is `--data-dir`, then `THEREABOUTS_DATA`, then the platform
default.

| Platform | Default |
| --- | --- |
| macOS | `~/Library/Application Support/Thereabouts` |
| Linux | `$XDG_DATA_HOME/thereabouts`, otherwise `~/.local/share/thereabouts` |
| Windows | `%LOCALAPPDATA%/Thereabouts` |

~~~text
<data-dir>/
  active.json                      the pointer to the active version of each family
  .lock                            held during install and remove
  .downloads/                      resumable partial archives
  .staging/                        archives being unpacked
  packs/<family>/<version>/        one installed pack
  dataset/<version>/               the Parquet dataset, when installed
~~~

`active.json` is authoritative: a family it omits counts as not installed even if
an older version is still on disk. Treat installed pack files as immutable.

## Commands

| Command | Does |
| --- | --- |
| `data install PACK... [--version V] [--from SRC]` | download, verify and activate packs |
| `data install dataset [--version V] [--from SRC]` | restore the Parquet dataset |
| `data list [--remote]` | local inventory, or the releases available |
| `data update` | upgrade every installed family to the newest release |
| `data update --check` | report a newer release and its download size; add `--exit-code` to exit 10 when there is one |
| `data prune [--yes]` | list, then delete, inactive versions and leftover downloads |
| `data update --prune [--yes]` | update, then prune |
| `data verify [--full]` | check sizes, or every hash with `--full` |
| `data remove PACK [--yes]` | remove a family |
| `data path` | print the resolved data directory |
| `info` | installed data identities, age in months and capabilities |

An install checks every archive's size and SHA-256, unpacks into staging, and
writes `active.json` atomically only after everything verified. A failed
install keeps the previous version. Progress goes to standard error, and
`--quiet` hides it. A dropped download resumes by itself a few times; after that,
run the same command again and it continues from the partial file. Archives are extracted with strict
path rules, so a hostile archive cannot write outside the store.

## Updating and freeing disk space

~~~sh
thereabouts data update --check   # is there a newer release, and how large is it?
thereabouts data update           # upgrade every installed family together
thereabouts data prune            # list what is unused, then ask before deleting
~~~

An update prints the download and disk cost first. It needs room for the new
version beside the old one, which stays on disk until you prune it. If a newer
release lacks a family you have installed, the command names the release and the
family, and the store stays on its current version. For a script, `--exit-code`
turns the check into an exit status:

~~~sh
thereabouts data update --check --exit-code --quiet > update.json
case $? in
  0)  echo "up to date" ;;
  10) thereabouts data update --prune --yes ;;
  *)  echo "check failed" >&2 ;;
esac
~~~

`data prune` deletes versions that are not active, incomplete versions left by an
interrupted removal, partial downloads and unfinished unpacking. It never touches the active version or `dataset/`. A
program that opened an old version before the update may still be reading it, so
restart long-running programs before you prune.

## The Parquet dataset

The dataset is a separate, larger download (about 2.6 GB for the first world
release). It restores to `dataset/<version>/` after reserving the space needed,
checks every file against the manifest, and moves the tree into place only when
complete. An existing version is verified, never overwritten.

## Offline guarantee

Opening a geocoder, running a lookup and starting the MCP server never contact
the network and never install anything. A missing pack raises or reports
`data_not_installed` with the exact command to run. Only `data install`,
`data list --remote` and `data update` use the network.

## Troubleshooting

- **Another install is running (exit 2).** Two installers share one store. Wait
  for the first to finish.
- **A stale lock after a crash.** Dead owners are recovered automatically. If the
  operating system reused the dead installer's process id, the lock can look
  live. Confirm no install is running, then delete `<data-dir>/.lock`.
- **Corrupt or incompatible data.** Run `thereabouts data verify --full`, then
  reinstall the family.
