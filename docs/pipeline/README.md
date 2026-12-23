# Thereabouts pipeline

The `pipeline` package builds Thereabouts from frozen sources through verified
geographic and lookup tables. All stages share configuration, a relative-path
ledger, resource admission, and one fingerprint rule. The former `build_data`
package has been removed. Versioned release assembly and fsspec publication are
implemented; real pack writing awaits the Rust client merge.

A **stage** owns one kind of work. A **unit** is a resumable item within a stage,
such as a source, country or H3 block. The **ledger** records a completed unit's
input fingerprint and the size and SHA256 of every output. Unit definitions are
retained separately from completions so that invalidating a completion schedules
work instead of removing it from the plan.

## Inspect an existing workspace

Install dependencies in this checkout, then use its interpreter. Every relative
`data/pipeline-work/` path below belongs to this checkout, never to the existing
workspace passed with `--root`:

```sh
mkdir -p data/pipeline-work/tmp
export TMPDIR="$PWD/data/pipeline-work/tmp"
UV_CACHE_DIR="$PWD/data/pipeline-work/cache" uv sync --all-extras --locked
.venv/bin/python -m pipeline plan --root /path/to/existing/data
.venv/bin/python -m pipeline status --root /path/to/existing/data
```

Pipeline runtime libraries are declared in the `pipeline` dependency group;
`dev` includes that group plus test, lint and typing tools. A runtime-only checkout
can use `uv sync --group pipeline --no-default-groups --locked`. The development
command above remains appropriate for running the full gate. Keep the locked
native library versions unchanged when combining this branch with the client.

`plan` reads the ledger and verifies output hashes. It reports current, stale and
new units, with `--details` explaining noncurrent units. Intentionally absent
reconciliation outputs and offloaded raw files have a separate `absent` count.
Their recorded hashes keep unchanged consumers current; a consumer that must run
first requires its missing direct inputs to be materialized. Remote custody is
recorded evidence; migration validation does not check remote objects.

For a legacy ledger, `plan` prints **SIMULATED ADOPTION** and verifies the proposed
migration in memory. It does not alter the saved identities or any workspace
file. After real migration, the same command compares the saved identities with
the current declarations and reports changes normally. `--ledger /path/to/copy`
selects another completion database for read-only inspection; artifact paths
still belong to `--root`.

`status` reports recorded units, recorded output bytes, locally present bytes and
missing files per ledger stage. It does not hash payloads or assert completion.
Read-only commands open SQLite with `mode=ro&immutable=1`, create no sidecars, and
refuse a nonempty WAL rather than silently ignore recent commits. Stop and
checkpoint any existing writer before inspection. No command here discovers or
contacts an upstream service.

Use `--report /path/outside/data/plan.json` to save a plan or status report. Dry-run
migration reports default to `.cache/pipeline/migration.json` in the current
working directory. Reports must remain outside the inspected data workspace.

## Configuration and identity

Structured defaults are merged with `config/sources/*.yaml`, `config/engines.yaml`, `config/release.yaml`, then
`config/pipeline.yaml`, an optional `config/profiles/<name>.yaml`, and `key=value`
overrides. Each source declares an `options_schema` dataclass, loaded without importing
its normalizer. Unknown adapter options fail during configuration loading:

```sh
.venv/bin/python -m pipeline plan --profile laptop \
  --root /path/to/existing/data resources.workers=2
```

Unknown keys, invalid types, invalid paths, missing stage packages, dependency
cycles and invalid resource limits are errors. The schema lives in
`pipeline/config`. Only the workspace root can be absolute; its configured
subdirectories and persisted artifact paths are relative to it. Paths cannot
escape through `..` or a symlink. Read-time symlink containment checks do not
replace persisted logical paths with resolved machine paths.

Each stage declares its entry module (`config/pipeline.yaml` `packages`),
configuration sections and native-library dependencies. Its identity hashes the
transitive closure of local Python imports from that entry module, including
shared helpers and package initializers; a test records every pipeline file
executed inside each stage's units and checks that it is in the closure. Runtime
implementation, the stage contract, the configuration schema and the
configuration loader and validators (`pipeline/config/{__init__,loader,
engine_validation}.py`) are excluded: they only parse and check values that
stages hash as declared config sections or unit parameters. Editing
`pipeline/config/release.py` therefore re-identifies only `dataset`, `packs` and
`publish`, and `pipeline/config/engines.py` only the geographic stages.
`fingerprints.closures(config)` dumps each stage's hashed files for review.
The source stages share only their controller identity. A `download` unit adds
only its pin; a `normalize` unit adds its pin, its adapter's import closure, its
policy-file hashes and its normalize settings. Transfer limits (`retries`,
`timeout_seconds`, `backoff_seconds`, `download_bytes`, `patience_seconds`) and
`upstream.url` are hashed by neither, so tuning them re-runs nothing. Native versions must match `uv.lock`; Shapely's GEOS version is also
included. Stages that use SQLite also hash its actual runtime library version,
because SQLite ships with Python rather than as a lockfile distribution. The
committed `.python-version` selects Python 3.12.8, used by the retained SQLite
artifacts; reproduction was measured with SQLite 3.47.1. Tests, fixtures, documentation and client source files are excluded.
The explicit `thereabouts.format.CELL_FORMAT_VERSION` participates where the cell
codec matters. Adding that constant does not change the encoding. The `packs`
identity also includes the Rust writer's encoding revisions, exported as
`thereabouts._core.CORE_REVISION` and `WRITER_REVISION`.

`config/engines.yaml` splits engine limits in two. `engines.batches` holds batch
and row-group sizes, which shape outputs and are hashed. `engines.runtime` holds
caches, spill and admission reservations, which only tune a machine and are
never hashed. `resources` is never hashed either: DuckDB writer queries order
rows by input position, so `duckdb_threads` cannot change a byte.

A unit hashes its own id, that identity, its parameters and the outputs it reads
upstream. Repository data files a unit reads at run time are parameters too: the
`examples/ground-truth/**` fixtures for the reconcile gate, `normalize_cells` quality and
`evaluate`, and `config/reviews/cities-pilot.yaml` for `evaluate` and
`lookups/manifest/current`. Each upstream output enters as its **role**, its size
and its SHA256. The output contract is that a unit may name directories after
its own inputs hash, and every other part of an output path is the same whenever
its inputs are; a role is the path without that inputs-hash directory. A
recorded JSON output, such as a manifest that lists upstream files, is hashed
with every path it names reduced to its role, using every inputs hash the ledger
has ever recorded (kept in its `inputs_hashes` table). If rebuilding an upstream
unit produces identical bytes, under a new inputs-hash directory or not, its
consumers are skipped; `plan` still lists them as provisionally stale, since it
cannot know the rebuilt bytes in advance. A dependency may name the roles it reads
(`Dependency.paths`, glob patterns); only those are hashed and restored. The
producing stage declares what consumers read: the source stage's `PARTITIONS`
says a normalize unit's partitions are exactly its Parquet outputs, and every
normalize dependency reads only those, so audits, reports and caches never stale
or restore a consumer. Recorded outputs embed neither their own
inputs hash nor an identity, and timings go to the run log, so a forced re-run
at the same identity is byte-identical. Files a source adapter keeps under
`work/<source>/` (extracted archives, SQLite indexes) are regenerated by every
run and are not recorded. Migration retains original input digests as
adoption evidence while source/engine-specific discovery is being ported.

## Sources and frozen versions

Each `config/sources/<name>.yaml` declares a name, adapter module, schema family,
upstream, attribution, byte limits, and typed normalization options. Adding a
source does not require editing a source-name list. The thirteen retained sources
are enabled. `plate_country` is declared but disabled because the retained
workspace has no build or payload inventory for it; enabling it requires an
explicit reviewed pin proposal.

`pins.lock` records, per source, exactly what its proposer produces: logical
input names, sizes, SHA256, ETag and Last-Modified validators, the release
string and the proposer's metadata. An unchanged refresh therefore merges as
unchanged. It stores no duplicate inventory document. Download inventories are
reconstructed from those file records and metadata. Large plate policies live in
`config/policies/plates/`, outside the structured configuration graph, and are
hashed only into the units that use them. An inventory found later under
the same raw directory is not assumed to describe the built output. In particular,
the committed geoBoundaries lock uses the manifest's resolved inventory.

```sh
# Read-only: compare the lock with an already-built workspace's exact manifests.
.venv/bin/python -m pipeline pins check --from-workspace /path/to/existing/data
# Resolve upstream, keep each payload in the workspace raw store (and the
# storage.gcs_raw mirror), and write a candidate lock plus a file-level diff.
.venv/bin/python -m pipeline pins update ghsl --root /path/to/workspace
# Review .cache/pipeline/pins-proposal.yaml and pins-proposal.diff.json.
# Accept those exact bytes without contacting upstream again.
.venv/bin/python -m pipeline pins update ghsl \
  --from-file .cache/pipeline/pins-proposal.yaml --accept
# Bootstrap from a built workspace's manifests, without upstream access.
.venv/bin/python -m pipeline pins update \
  --from-workspace /path/to/existing/data --accept
```

Only `pins update` resolves upstream versions. Without `--accept`, it writes a
proposal and a JSON diff while leaving `pins.lock` unchanged. `--proposal PATH`
selects the candidate output; its companion diff uses `.diff.json`. Inspect the
candidate before accepting it with `--from-file ... --accept`; running a fresh
upstream proposal with `--accept` accepts freshly resolved bytes instead.
An unchanged inspection preserves the previous pin, including its timestamp.

Each `config/sources/*.yaml` names its `proposer:`, a module whose
`propose(settings)` resolves upstream. Catalogs in `config/proposals/` declare file
selections, GitHub commit/release selectors, IANA versions and Overture listing
prefixes. geoBoundaries resolves every selected layer to a complete commit and
repairs contradictory ALL records through the country's API. GeoNames and OSM
release dates come from publisher Last-Modified evidence. GHSL's reviewed
release URL is explicit in its catalog; its checksum is recomputed. Plate URLs
remain the reviewed evidence set in the plate policy, including frozen Wikipedia
revisions; changing that set requires policy review. The disabled plate-country
catalog is empty until the owner selects evidence URLs.

Upstream proposals require the workspace that keeps their payloads (`--root` or
`--profile`). Each payload is HEADed, then streamed once into
`raw/<source>/sha256/<sha256>` while it is hashed, and copied to
`storage.gcs_raw` when one is configured, so the later download is a local or
mirror restore even if upstream has rewritten the file since. Per-file progress
(`raw/<source>/proposal-progress.json`) lets an interrupted proposal reuse every
payload whose strong ETag or Last-Modified and size are unchanged. Conditional
requests and size/ETag checks reject an upstream object changing during
inspection. Publisher checksums are verified where they exist: the DB-IP MD5
reviewed in its catalog, and the geoBoundaries Git LFS object id, which must
equal the SHA256. Requests name the project and its URL in `User-Agent`. Tests
use only loopback HTTP. No real upstream proposal has been exercised yet.
`pins check` without `--from-workspace` checks lock structure and hashes only;
it does not verify upstream availability or remote mirror custody.

On a separate writable workspace, `run --through normalize` downloads every
enabled source and publishes its normalized manifest. Configure
`storage.gcs_raw=gs://BUCKET/raw` for production execution (the `vm` profile reads it
from the `THEREABOUTS_GCS_RAW` environment variable); local tests use
`storage.gcs_raw=file:///absolute/path/to/a/mirror` or `memory://mirror`.
The fsspec GCS driver is pinned in `uv.lock`. No cloud operation was used to test
this implementation.

Raw inputs are content-addressed: `raw/<source>/sha256/<sha256>`, with
`raw/<source>/inventory.json` mapping each logical name to its object.
Normalizers read by logical name through `SourceContext.input`, so a new pin
with the same name and new bytes is a new object; names that pin identical
bytes share one. Downloads reuse a verified local object (one that fails
verification is deleted and fetched again), then restore from
`storage.gcs_raw/sha256/<sha256>`, then fetch the frozen upstream URL with the
pinned conditional headers; restored bytes must match the pinned size and
SHA256. Every pinned object of the current lock is held in the `sha256/`
mirror, so the lock records no legacy offload prefixes. Each object is then
mirrored;
an existing mirror object is vouched for by its size and the service's MD5 or
CRC32C rather than read back.

Transfers write to a `.part` file while hashing. A body that ends early, a reset
connection, 408, 429 and 5xx are retried with jittered backoff (doubling from
`limits.backoff_seconds` up to `limits.timeout_seconds`) until `limits.retries`
consecutive failures or `limits.patience_seconds` (15 minutes) pass without new
bytes; any progress resets both. Retries resume the part with HTTP `Range`
when the publisher answers 206, and restart from byte 0 when it ignores the
range, answers 416, or the resumed object fails its checksum. Other 4xx
statuses, such as 404 and 412, fail at once. Mirror reads and writes use the
same retry rules.

Normalize streams bounded partitions and retains source identities, licences,
and rejection evidence. GeoNames extraction/index and Overture parent-index
caches are regenerated before row conversion and remain tracked normalize
outputs. Plate parsing rules now live in YAML. PDF evidence requires the
configured Poppler `pdftotext` version (25.11.0 was measured on the development machine);
this is a prerequisite for future PDF normalization, not evidence of the version
used by every historical build.

## Geographic stages

Each geographic stage supplies its own parameter callback. Shared runtime code
only applies the returned policy, reservation and discovery-refresh decision.
`config/engines.yaml` names the land, urban-centre, registration and plate-country
source roles; source `kind` selects place/area inventory and lookup behavior.
Changing a source's name does not change those decisions. `engines.name_sources`
names the sources, with their partition kinds, that the `lookups/names/world`
unit reads alongside every `normalize_cells/places/<cc>`; it is empty, and the
unit absent, until a names table is built. Unknown role references and
incompatible source kinds fail configuration loading before workspace writes.

Reconciliation extracts and links each country, builds canonical entities and
land, then verifies country quality. Cells index resolution-3 blocks, derive
compact resolution-8 answers, and retain an immutable base manifest. Cities
build canonical city indexes and mappings; evaluate checks the pilot and its
policy-bound review. Normalize-cells applies city semantics and checks stored
output. Lookups preserve every source row while adding code or spatial links,
then enforce cross-table references and publish the final manifest.

```sh
# Use a separate writable workspace with reviewed pins and local inputs/mirror.
.venv/bin/python -m pipeline plan --root /path/to/new/workspace
.venv/bin/python -m pipeline run --root /path/to/new/workspace --through reconcile
.venv/bin/python -m pipeline run --root /path/to/new/workspace --through lookups
```

These are future build commands, never commands run against the protected data
for this refactor. The default selection is worldwide. For a small development
workspace, `engines.countries=[ZZ] engines.blocks=[83754efffffffff]` selects units;
every country required by a selected block must be included. Full pilot
acceptance still requires all configured pilot countries. A newly built block
index refreshes discovery during the same run. Corruption invalidates its unit;
unchanged verified outputs are skipped. Missing adopted inputs regenerate before
a consumer actually runs, including the deliberately deleted source caches and
reconciliation outputs.

`config/policies/reconcile.yaml` holds reconciliation conventions. City policy
is `config/policies/cities/common.yaml` plus country files. The
[city granularity rules](city-policy.md#city-granularity-rules) define their
city-part and independent-neighbour conventions. Their exact resolved
canonical fingerprints match the previous JSON; tests cover every two-letter
country projection. `config/reviews/cities-pilot.yaml` retains the historical
owner approval and two precisely scoped boundary exceptions. An exception names
its boundary by stable upstream origins (`osm:r134579`), never by reconcile area
IDs, which every rebuild renumbers, and lists each lost cell with the city that
now answers it; the file header documents the format. Editing the policy
requires a matching reviewed fingerprint. Review validation occurs before any
writable workspace opens. Evaluation fixtures live under `examples/ground-truth/` (the root `eval`
symlink keeps the recorded stage identities valid until the next full source
refresh, when the code paths move too), outside build
identities; changing a fixture alone does not regenerate geographic data.
Evaluation is an execution prerequisite for normalization: a failed gate stops
the run. Its receipt is not consumed as geographic data, so a changed review
alone does not rebuild unaffected countries. Country units hash their resolved
common and country policy; blocks hash the policies of their contributing countries.

`config/policies/quality.yaml` sets `gates.blocking_scope` for the lookups
manifest, the cross-country gate over every `normalize_cells` quality report.
Its value and the reviewed countries are parameters of
`lookups/manifest/current` alone, so editing it re-runs only that unit. A
reviewed country is one in the reconcile policy `pilot` or the city policy
`pilot`, one with its own city policy file, or one named by a boundary exception
in `config/reviews/cities-pilot.yaml`. With `reviewed`, the default, an
uncredited boundary loss or a footprint failure stops the manifest only in a
reviewed country. Every other country's findings are advisory: they are kept,
the run log reports their totals and the manifest is still written. With `all`,
every country's findings stop it. Integrity, reference, neighbour and
named-point failures stop it in either scope. The unit's `quality.json` holds:

- `failed_spatial_gates`: the findings that stop the manifest, by kind
  (`all_boundaries`, `footprints`, `neighbours`, `named`);
- `advisory_spatial_gates`: unreviewed countries' `all_boundaries` and
  `footprints` findings;
- `gate_scope`: the scope, the reviewed countries, blocking and advisory totals
  (`countries`, `boundary_losses`, `lost_cells`, `footprint_failures`) and the
  same counts `by_country` with a `reviewed` flag;
- `boundary_losses`, every measured loss before exceptions are credited, and
  `boundary_exceptions`, the exceptions applied.

Footprint findings carry their report's `country`. `manifest.json` repeats the
scope, the reviewed countries and the advisory totals as `quality_gates`. The
`dataset` stage copies them into the dataset `manifest.json`, adding the
`quality.json` record as `report`, and the dataset README summarizes them.
Assembly, in the stage or `release prepare`, refuses an input manifest without
`quality_gates`. The world end-to-end test checks both against the workspace's
lookups manifest.

The optional `plate_country` stage derives syntax, priors, coverage and an
inference bundle from normalized pinned evidence. Its `plate_country/world` unit,
and the lookups manifest's dependency on it, exist while the registration source
is enabled. It reads the registration partitions, and the plate-country evidence
unit only when that source is enabled and has an available pin. Its resolver preserves ambiguity and verifies bundle/table
checksums before use. The retained workspace has no reviewed plate-country raw
inventory, so only synthetic inputs exercise this engine here.

New outputs use configured `reconciled/`, `cities/`, `cells/` and `work/` paths,
with immutable input-hash subdirectories. `cells/base/current.json` points to the
base manifest; `cells/current.json` points to the verified normalized manifest.
Every artifact record is relative to the workspace root. The release schema and
worked reads are in [../dataset/README.md](../dataset/README.md). The pack stage calls the client-owned
`thereabouts._core.write_pack(dataset_dir, family, output_dir, options)` binding.
The old pipeline pack format and exporters have been removed; real pack builds
require the Rust client branch to merge.

The old controller-specific tests were retired with their controllers. Their
shared-runtime replacements and preserved source/engine decisions are tested
under `tests/pipeline/`. To reproduce the bounded read-only pilot proof, keep
scratch in this checkout:

```sh
THEREABOUTS_PIPELINE_DATA=/path/to/existing/data TMPDIR="$PWD/data/pipeline-work/tmp" \
  .venv/bin/pytest tests/pipeline/test_pilot_equivalence.py -q \
  --basetemp data/pipeline-work/pilot-proof
```

This reads existing normalized sources, reconstructs only Malaysia and the
complete land features intersecting one block's search window, writes locally,
and compares both radius settings with the retained pilot Parquets. It does not
execute a stage against the existing workspace.

## Migration and its boundary

First review a dry run:

```sh
.venv/bin/python -m pipeline migrate --dry-run --root /path/to/existing/data \
  --report .cache/pipeline/migration.json
```

The report identifies every retained/dropped legacy row, path relocation, JSON
rewrite and proposed JSON evidence copy, with before/after checksums. The mapping
rules are in `pipeline/migration/mapping.py`; unrecognized stages, conflicting
artifacts and missing/corrupt outputs stop adoption. The migration never repairs
a discrepancy by rebuilding.

Base-cell records are matched to the selected immutable base by block/country,
original table identity and content hash. They cannot be verified through an
active `golden` symlink that now points at normalized cells. Superseded pilot,
normalization and lookup receipts are dropped; the old ledger remains backed up.
GeoNames extraction/index and Overture index outputs remain owned by normalize.
Present bytes must re-verify. Deliberately deleted caches are adopted as absent
only under `work/geonames/` and `work/overture/`, tied to the matching normalize
source. A future normalize rebuild must regenerate those caches first. Reconciliation
absence is allowed only under `reconciled/` and `work/reconcile/`; those units
retain recorded hashes and `outputs_absent`.
Missing raw payloads require an offload receipt bound to the exact source
manifest. Present corrupt files are never excused by either mechanism.

Six plate-source auxiliary JSON files originally lived in the repository. The
migration verifies their original recorded hashes, proposes byte-identical
copies under `raw/plates/configuration/<sha256>/`, and makes their references
portable. JSON repairs preserve indentation, separators, key order and unchanged
tokens, and update file-record hashes only when the original bytes match;
a historical review whose hashes do not match current evidence is not silently
rebound to that evidence. Parquet and SQLite data payloads are never rewritten.

The reviewer, after reviewing the proposed changes, applies the combined steps:

```sh
.venv/bin/python -m pipeline migrate --root /path/to/existing/data \
  --report .cache/pipeline/migration-applied.json
.venv/bin/python -m pipeline migrate check --root /path/to/existing/data
.venv/bin/python -m pipeline plan --root /path/to/existing/data
```

`migrate paths` performs the optional path-only step; `migrate adopt` also performs
any remaining path changes. Prefer the combined command. A path-only ledger is
still legacy and its printed stage counts describe the subsequent adoption.
`migrate check` is read-only. Applying the migration again checks the existing
adoption and makes no further workspace changes.

When a ported implementation replaces a retained stage, run
`migrate handover --dry-run` against its adopted ledger. It requires identical
independently discovered unit keys and re-verifies every present output. Only
identity, unit parameters and input hash may change; outputs and completion
history stay intact. A real `migrate handover` applies that one-time proposal.
The command refuses a second identity change after handover. Against a legacy
ledger, its dry run first simulates adoption; it cannot apply a handover until
adoption has actually been applied. Simulated zero-stale results check mapping
and hashes only, not engine equivalence.

Apply and recovery first check write permission on every target directory and
print exact commands to enable and restore it. They make no workspace changes
when permission is missing. An existing backup must match the original ledger
hash, including across separate paths/adopt operations.

The apply operation saves `work/ledger.pre-migration.sqlite3`, journals the
original JSON metadata, publishes changed JSON atomically, and replaces the
prepared ledger last. A subsequent apply recovers an interrupted transaction
before preparing another one. Recovery refuses metadata that was manually
changed after interruption. Stop old builders before migrating, and do not run
them against an adopted workspace. Removing the old checkout-name symlink is a
separate reviewer action after migration verification; the migration does not
remove it because it lies outside the worktree.

The real workspace is read-only for migration implementation and validation.
The opt-in world test applies migration to a copied ledger and copied JSON
inside this worktree, then checks that ledger using the original payloads as read-only evidence. It
copies no Parquet tree and creates no hard links.

## Execution and resource limits

The runtime runner implements `run [--through STAGE | --only STAGE]`. Download
and normalize execute frozen source pins, followed by the ported geographic
engines and release stages. Use execution only on a separate writable workspace,
never the protected existing workspace used for this redesign.

With `resources.workers` above one, units run in forked worker processes
(`resources.executor: process`, the default) or in threads of the runner
(`thread`), where Python-heavy units share one interpreter lock. One worker
always runs in the runner itself. Worker processes are started per stage and
only run units: the runner keeps the only ledger connection, every admission
decision and the run log. A child reads ledger records and asks for admission
over its pipe, and its log lines reach the run log. The runner records each
finished unit and computes its receipt digests.

Before each unit starts, the resource guard requires at least 5,000,000,000 free
disk bytes, the configured workspace allowance and memory headroom;
`resources.rss_limit` is per worker, so the runner and its worker processes may
hold `rss_limit * workers` together. Memory is summed over the process tree in
the runner: proportional set size on Linux, so pages a forked worker still
shares count once, and resident size elsewhere. It is sampled at most once per
`resources.memory_scan_seconds` (5 seconds by default), because reading it walks
every page table. Admission pauses and logs its reason on resource pressure, and
after `resources.admission_timeout_seconds` (30 minutes by default) it fails,
naming the exhausted limits. Concurrent
workers share declared disk reservations. Workspace size is measured at most
once per `resources.workspace_scan_seconds` (60 seconds by default), outside the
admission lock; completed output bytes and active reservations are accounted for
between scans. Streaming source normalizers account for each allocation and
refresh the measured total at their unit boundary, including removed scratch
files. Free disk and RSS are checked before every admission.
These admission checks do not impose limits on arbitrary stage code.
The laptop profile defaults to one worker, one DuckDB thread, 1 GB DuckDB memory
and a 2 GB RSS allowance. The VM profile (a 32 GB, eight-vCPU machine) runs seven worker
processes with 2 GB DuckDB memory and 3.8 GB of memory each, a 250 GB workspace
allowance and the 5 GB floor. Concurrent units never share an output directory, a prepared GEOS
geometry or recipe parameters they may edit. Engine-specific limits live in
`config/engines.yaml`; the completed pilot measurements are in the status report.

Every stage identity is computed once, when a run starts. Each file read into an
identity or a parameter (code, `uv.lock`, policies, declared data files) is
watched; when one changes during the run, the run stops scheduling at the next
unit boundary, records nothing more, and names the file. Restart to rebuild with
the edited files. A first Ctrl-C, or a failing unit, also stops scheduling; the
running units finish and those that succeed are recorded. A second Ctrl-C stops
waiting and terminates worker processes. Workers ignore Ctrl-C themselves and exit
with the runner. A unit that fails in a worker reports the worker's traceback; a
worker that dies, for example killed for memory, is reported with its signal,
and its unit is never recorded.

Run logs and summaries go in `work/runs/<UTC timestamp>/`. Atomic outputs use a
sibling `.part` file, fsync and replacement; failed publication does not complete
a unit. Stage finalization is idempotent and retried even when every unit was
already committed, so an interrupted manifest publication is recoverable.
`--only` refreshes the selected stage's declared ancestors when needed; it does
not run unrelated units. `invalidate STAGE [--units ID ...] --yes` removes completion
records only, retaining unit definitions and payloads. It requires an adopted ledger,
`--yes` and a workspace writer lock. Do not use either write command against the
real workspace during migration validation.

Outputs live under their unit's inputs hash, so a rebuild leaves the superseded
copy behind. `gc [--dry-run]` takes the writer lock and removes inputs-hash
directories that hold no file a ledger record, or a recorded JSON output, names.
It also removes orphan `.part` files, writer `.building` directories and DuckDB
`spill` directories; nothing under `raw/` is touched. A consumer skipped by early
cutoff still names the copy it was built from, which stays until that consumer
is rebuilt. Read-only commands refuse a ledger with a hot rollback journal;
writer commands roll it back under the writer lock.

## Validation and historical evidence

```sh
.venv/bin/pytest --basetemp=data/pipeline-work/pytest
.venv/bin/ruff check
.venv/bin/ruff format --check
.venv/bin/mypy
# Explicit opt-in; reads real payloads and writes only copies in this worktree.
THEREABOUTS_PIPELINE_DATA=/path/to/existing/data .venv/bin/pytest \
  tests/pipeline/test_world_adoption.py --basetemp=data/pipeline-work/world-proof -s
```

The ordinary tests use small synthetic inputs and the existing network guard.
The world proof has the existing `world` marker, enforces a worktree-local test
output and checks disk before copying. It is excluded unless the environment
variable is supplied. Leave capacity for its copied ledger/metadata in addition
to any concurrently running scratch job.

The client owns the current [binary format](../dataset/pack-format.md) and
writer. The [dataset README](../dataset/README.md) is the rendered release
schema, measured inventory and runnable reader guide.

Logical table comparisons are available through `python -m pipeline digest
DATASET --output REPORT.json --temp-dir SCRATCH [--compare BASELINE.json]`.
The command reads the dataset and writes only to the explicitly separate report
and scratch directories. Row order, partitioning and Parquet metadata do not
change its digest.

Engine grid sizes, batch counts, SQLite caches and DuckDB budgets are supplied
from configuration. Engines no longer construct fallback limits. The table
contract still requires H3 resolution 8 and the shared block codec requires 3;
configuration validation rejects incompatible changes before execution.

Each enabled source's `download_bytes` allows twice the bytes in its retained
pin. The source YAML records that measured baseline. This is a capacity allowance
for one release up to twice the retained size, not a prediction of upstream growth;
review the proposal's sizes before accepting a larger release. Disabled
`plate_country` remains at zero until its inputs are chosen. The VM profile sets
`storage.gcs_raw` to the retained raw-mirror location.

## Versioned releases

`dataset`, `packs` and `publish` are registered stages but discover no units until
`release.enabled=true` and a version is configured. Versions use `YYYY.MM[.patch]`;
quote numeric-looking strings in YAML or dot-list arguments, for example
`'release.version="2026.10"'`. A version's contents cannot be replaced in place.
Fill the contact, citation, documentation and release bucket region in
`config/release.yaml` before a public release.

The dataset stage consumes the completed `lookups/manifest/current` unit, whose
manifest includes normalized cells and country catalogues. It checks each input's
SHA256, row count and schema before and after reading. Cell files group resolution-3
blocks by a resolution-1 parent (up to 49 blocks); the world routing has at most
842 groups. Within each file, every retained block occupies one Parquet row
group, sorted by block. The cells manifest entry's `blocks` list maps each block
to its zero-based `row_group` and `rows`. Empty blocks are omitted. Buffering is
bounded by one block's reference-cell count; `row_group_rows` controls other
tables. The full reader contract is in the dataset README's Cell keys section.
`config/dataset.yaml` declares every retained table schema (nineteen, including
`names` and the four plate tables), their keys, column meanings, units and
physical nullability. Cell groups must use resolution 1, the writer's only
layout.

Before any document is written, assembly closes the dataset's place references
(`pipeline/release/references.py`). Every declared relationship to `places`,
`canonical_cities` or `countries`, every `place_ids` list and every country code
the writer looks up as `country:<code>` (`places.country_code`,
`phone_metadata.territory`, `phone_prefixes.country_codes`) must name an existing
key. `release.dataset.closure` in `config/release.yaml` decides a missing key:
`place_aliases` rewrites it to the key that covers it (a list keeps one copy),
`excluded_places` drops the rows that name it, and `unknown_places` (`fail` by
default, or `exclude`) handles any other. Rows of cells, `place_to_city` and the
referenced tables are never dropped, and an existing key is never rewritten. The
refusal names every missing key per table and column. Rewritten files keep their
row groups, so cells keep their block index. The manifest's `closure` object
counts every rewritten and dropped row per table, column and key, and the README
lists them. The 2026.10 world inputs need two aliases: libphonenumber's `AC`
(+247) and `TA` (+290), which GeoNames includes in `SH`.

Then assembly checks the pack writer's place-reference rules
(`pipeline/release/closure.py`): every ID that cells, forward tables,
canonical cities and country, state, city or self-normalized places reach,
following country, parent, sovereign and normalized city, is one unique place;
a reached place's mapping equals its normalized city; names name canonical
cities. A dataset the writer would refuse is never published. At world scale
the check reads six reference columns of about 6.9 M places (about 25 s and
3 GB peak in a synthetic measurement). The dataset also carries the generated
`DATA_DICTIONARY.md` and `data_dictionary.json`; the core pack ships the same
pair as notices for the MCP server.

Parquet, documents, per-table logical digests and the manifest are built in an
owned temporary directory, then published together. The output cap applies before
each write, including Parquet footers. Resource admission accounts for output
bytes and reserves digest scratch. Logical digests preserve duplicates and do not
depend on row order, compression or file boundaries. `CHANGES.md` compares with
`release.previous_version` when supplied; the prior release is verified first.
The prior digest is an explicit unit parameter. The current manifest references
all output files and is the last local publication boundary.

`release prepare` is a standalone use of the same assembler for an existing,
completed snapshot. It requires a separate output root; it neither migrates nor
creates a ledger for the input. Its identity uses the same stage fingerprint and
an explicit input manifest hash. Both entry points verify the lock against the
normalized input inventories; changing pins without rebuilding cannot silently
relabel that input evidence. Prepare only from a completed snapshot of the same
build: this command does not run the source workspace or repair stale stages.
For the measured read-only subset:

```sh
.venv/bin/python -m pipeline release prepare \
  --from /path/to/existing/data/golden --root "$PWD" --version 2026.10 \
  paths.dataset=data/dataset paths.work=data/pipeline-work/work \
  'release.countries=[MY,SG]' \
  'release.blocks=[836505fffffffff,836500fffffffff,836526fffffffff]' \
  release.dataset.max_output_bytes=412318215 resources.max_workspace=3000000000 \
  'release.packs.families=[]' --report data/pipeline-work/release-prepare.json
```

The release's README examples can be run against the exported dataset by an
example runner, which needs the reader's optional `pandas`, `pyarrow`, `duckdb` and
`h3` packages. Pandas is not a pipeline runtime dependency. This task tested it
using worktree-local copies of already-installed pandas 2.2.2 and NumPy 1.26.4;
the pipeline environment retains its locked NumPy 2.3.5. No package was fetched.
The README template is `config/templates/dataset-readme.md`; the rendered copy
is committed as [../dataset/README.md](../dataset/README.md).

`packs` delegates each configured family to
`thereabouts._core.write_pack(dataset_dir, family, output_dir, options)`. The
adapter adds source notices and input provenance and re-verifies returned files.
The writer is now exercised through the runner with grouped synthetic Parquet,
including core-before-forward dependencies, full verification, local console
installation, idempotence and corrupt archive rejection. The real MY/SG proof
is recorded in [CLIENT_RELEASE_MEASUREMENTS.json](https://github.com/brightertiger/thereabouts/blob/main/tests/benchmarks/measurements/CLIENT_RELEASE_MEASUREMENTS.json).

For an already prepared dataset, run only its local release stages:

```sh
python -m pipeline release packs --root /path/to/release-workspace --version 2026.10 \
  paths.dataset=dataset paths.packs=packs paths.work=work \
  'release.packs.families=[core,postal,airports,locode,phone,ip]'
thereabouts --data-dir /path/to/store data install core postal airports locode phone ip \
  --from /path/to/release-workspace/packs/2026.10 --yes
```

This command registers the verified prepared dataset in a local ledger and runs
the packs stage; it never schedules acquisition or geographic stages. Core is
an explicit prerequisite for every forward family. Its path is supplied as the
writer's core_pack option, so forward manifests pin its exact catalogue.
A final index unit depends on every requested family and produces index.json.
Each family also produces a deterministic `<family>.tar.zst` archive. Their
hashes and sizes are the client release-index records; --from accepts this
local directory. Core includes the city-name index, with alternate names; the
default selection is core plus six forward packs, plates included.

Before its archive exists, each family unit accepts the pack
(`pipeline/release/acceptance.py`). A child process at
`release.acceptance.open_files` (256) opens it with the installed reader,
verifies it in full and answers seeded samples drawn from the dataset
(`samples.py`): land cells against their country, state and city IDs; unstored
cells of covered blocks as `not_found`/`no_land`; canonical and alternate
names; postal codes, airports by IATA and ICAO, LOCODEs, IPv4 and IPv6 ranges
and phone prefixes by their own keys and places; plates built from known codes;
and the shared vectors whose answers do not depend on data. Each check must
agree on at least its `release.acceptance.minimum` share; otherwise the unit
fails and leaves `packs/<version>/acceptance/<family>.failed.json`. A passing
report, `packs/<version>/acceptance/<family>.json`, has no timings (those go to
the run log), so a rebuild writes the same bytes. Thresholds, sample sizes and
the vector files are part of the unit parameters.

### The optional nearest family

`nearest` (k nearest airports, cities or postal codes) is supported but not in
the default `release.packs.families`; name it to build it, for example
`'release.packs.families=[core,postal,airports,locode,phone,ip,plates,nearest]'`.
Like core it is standalone: it reads only the `airports`, `canonical_cities` and
`postal_codes` tables, gets no `core_pack` option and has no dependency on the
core unit, so `'release.packs.families=[nearest]'` alone is valid. Its
acceptance (`pipeline/release/nearest.py`) draws `release.acceptance.nearest_origins`
(1,000) seeded origins per layer, half uniform on the sphere and half near an
admitted row. Pairs of origins take turns: default filters, wider filters (any
airport type, any population, k=10), one `country`, or a `max_km` of 1, 10, 100
or 1,000 km. It compares the reader's answer with a brute-force haversine over
every admitted input row, applying the design's rules on its own: same places,
points and order, `distance_km` within its 0.001 km rounding. Postal rows are
grouped as the design requires: one code per country and normalized code, then
one row per country and microdegree point, the codes in byte-length then bytewise
order, so the whole postal item, `codes_at_point` and `other_codes` included, is
compared. An origin whose top k+1 holds two different points less than 1 mm
apart, or a distance within 1 mm of `max_km`, is not applicable. The checks are
`nearest_airport`, `nearest_city` and `nearest_postal`.

The world pack is built on GitHub, never on a laptop: the **Data nearest**
workflow (`.github/workflows/data-nearest.yml`, run by hand with `data_version`,
default `2026.10`, and `release_tag`, default `v2026.10`). With a read-only
token it downloads `index.json`, `dataset-manifest.json`, `manifest.json`,
`DATA_LICENSES.md` and the three table zips from the release, then runs
`tests/tools/build_standalone_world.py`. That script checks every download by size and
SHA-256 against `dataset-manifest.json` (itself against `index.json`), lists each
zip with the clients' reader, re-checks each extracted file, writes the pack with
the packs stage's own writer options, accepts it as above and archives it as
the stage does, so the bytes equal what `release packs` would build from the
same dataset. The workflow artifact `nearest-<version>` holds `nearest.tar.zst`,
its `.sha256`, `acceptance-nearest.json`, `index-nearest.json` (the family's
release-index record) and `nearest-stats.json` (rows per layer, postal points
and postal codes separately, packed and unpacked bytes, acceptance counts). It publishes nothing; adding the pack to a
release is a separate, owner-approved step.

### The optional timezone family

`timezone` (the IANA timezone at a coordinate, on land or at sea) works the same
way: standalone, not in the default list, built with
`'release.packs.families=[timezone]'`. It reads only the `timezone_cells` table.
Its acceptance (`pipeline/release/timezone.py`) draws
`release.acceptance.timezone_points` (20,000) seeded points, in turn uniform on the
sphere, near a stored cell and in a cell that two zones store. It compares the
reader's zones with those of every source cell that contains the point. The check
is `timezone`.

The **Data timezone** workflow (`.github/workflows/data-timezone.yml`) builds the
world pack on GitHub from `dataset-timezone_cells.zip` with the same script
(`--family timezone`), answers one point at sea and one on land, and writes the
download and unpacked size to the job summary. Its artifact is
`timezone-<version>`. It publishes nothing.

Publication reads a verified dataset and uploads `dataset/<version>/`, then
`packs/<version>/` with the archives, the version index and the acceptance
reports; loose pack artifacts are not uploaded. Each object is uploaded through
an fsspec transaction, re-hashed from the backend, and skipped if already
present with the correct size and checksum. Conflicting objects are refused
before uploading; investigate them instead of overwriting a published version.
The same inventory receipt is committed last as `dataset/<version>/_SUCCESS` and
`packs/<version>/_SUCCESS`, then the aggregate `packs/index.json` is merged.
A published document containing `OWNER DECISION` is refused unless
`release.publish.private=true`, which is only for a private staging copy and is
recorded as `unresolved` in the result. `release upload --dry-run` performs
inventory and remote checks without creating objects or a success marker. The
runner's `publish` stage performs the upload; `release upload` is its explicit
standalone counterpart and first requires the workspace ledger to hold completed
`dataset` and `packs` units whose recorded outputs are exactly the manifest,
archives, acceptance reports and index being uploaded.

```sh
.venv/bin/python -m pipeline release upload --root "$PWD" --version 2026.10 \
  paths.dataset=data/dataset 'release.packs.families=[]' \
  "storage.s3_release=file://$PWD/data/pipeline-work/local-release" --dry-run
# Omit --dry-run only for the explicitly selected destination.
.venv/bin/python -m pipeline release registry --root "$PWD" --version 2026.10 \
  storage.s3_release=s3://OWNER-DECISION-BUCKET \
  --report docs/pipeline/release-registry.yaml
```

The same generic upload implementation supports `memory://` and local files in
tests. `s3fs` (2026.9.0, matching the locked fsspec) is locked in the pipeline
group for `s3://` destinations; its real multipart behaviour remains owner
validation before cloud publication. GCS raw-mirror support is separate and uses
the locked `gcsfs` dependency. No remote backend is contacted by tests.

The end-to-end test of spec §9 is `tests/e2e/world_e2e.py` (marker `world`,
deselected by default). Pointed at a staged release through
`THEREABOUTS_E2E_RELEASE`, it serves the packs over loopback HTTP and checks:
installation through the Python console, Node and the CLI at `ulimit -n 256`,
`verify --full`, `update --check`, seeded reverse and forward checks, the city
points, world-safe vectors per client, cross-client JSON, an MCP stdio client and
every skill example. It writes a Markdown report.
`tests/e2e/test_fixture_e2e.py` runs the same driver on a fixture-scale release.

The owner-run [release procedure](release-procedure.md) covers migration and
symlink removal, preparing the build machine, the monthly pin/build cycle, staging
checks and registry submission. The registry PR text is a draft for future
execution.
