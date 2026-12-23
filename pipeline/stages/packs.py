"""Build core before forward packs, accept each with the real reader, then index.

Standalone families (core, nearest, timezone) read only the dataset; forward
families pin the release's core pack and are built after it.
"""

from dataclasses import asdict
from pathlib import Path
from typing import cast

from pipeline.config.release import (
    NEAREST_CHECKS,
    STANDALONE_FAMILIES,
    TIMEZONE_CHECKS,
    AcceptanceSettings,
)
from pipeline.release import acceptance, bundle, client, samples
from pipeline.runtime.jsonio import Object
from pipeline.runtime.paths import located
from pipeline.runtime.records import Dependency

from .contract import Context, Unit
from .release import ReleaseStage


def acceptance_parameters(settings: AcceptanceSettings, family: str) -> Object:
    """Acceptance settings in a family's recipe; an optional family's stay in its own.

    So adding an optional family leaves every other family's recipe unchanged.
    """
    value = cast(Object, asdict(settings))
    for owner, setting, checks in (
        ("nearest", "nearest_origins", NEAREST_CHECKS),
        ("timezone", "timezone_points", TIMEZONE_CHECKS),
    ):
        if family != owner:
            del value[setting]
            minimum = cast(dict[str, float], value["minimum"])
            value["minimum"] = {
                name: share for name, share in minimum.items() if name not in checks
            }
    return value


class PacksStage(ReleaseStage):
    def units(self, ctx: Context) -> list[Unit]:
        if not ctx.config.release.enabled:
            return []
        version = ctx.config.release.version
        families = ctx.config.release.packs.families
        pinned = [family for family in families if family not in STANDALONE_FAMILIES]
        if pinned and "core" not in families:
            raise ValueError("Forward pack releases must include the core family")
        vectors = samples.vectors_digest()
        units = [
            self.unit(
                ctx,
                f"{version}/{family}",
                {
                    "family": family,
                    "version": version,
                    # Thresholds, sample sizes and the shared vectors decide acceptance.
                    "acceptance": acceptance_parameters(
                        ctx.config.release.acceptance, family
                    ),
                    "vectors": vectors,
                },
                (Dependency("dataset", version),)
                + (
                    ()
                    if family in STANDALONE_FAMILIES
                    else (Dependency("packs", f"{version}/core"),)
                ),
            )
            for family in families
        ]
        if families:
            units.append(
                self.unit(
                    ctx,
                    f"{version}/index",
                    {"version": version},
                    tuple(
                        Dependency("packs", f"{version}/{family}")
                        for family in families
                    ),
                )
            )
        return units

    def run(self, ctx: Context, unit: Unit) -> list[Path]:
        self.check_writable(ctx)
        version, family = unit.recipe.unit_id.split("/")
        root = located(ctx.root, ctx.config.paths.packs) / version
        if family == "index":
            return [bundle.index(root, version, ctx.config.release.packs.families)]
        dataset = located(ctx.root, ctx.config.paths.dataset) / version
        output = root / family
        paths = client.write(dataset, family, output, version, client.binding())
        # A pack the reader cannot serve correctly is never archived.
        report = acceptance.accept(
            dataset, root, family, version, ctx.config.release.acceptance, ctx.log
        )
        return [*paths, report, bundle.archive(output, ctx.guard)]
