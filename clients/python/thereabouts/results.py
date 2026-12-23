"""Frozen, detached result objects matching the Rust core's JSON contract."""

from dataclasses import asdict, dataclass
from typing import Any


@dataclass(frozen=True, slots=True)
class Point:
    lat: float
    lon: float


@dataclass(frozen=True, slots=True)
class Country:
    code: str
    code3: str | None
    name: str


@dataclass(frozen=True, slots=True)
class State:
    code: str | None
    name: str


@dataclass(frozen=True, slots=True)
class City:
    id: str
    name: str
    name_en: str | None
    kind: str
    population: int | None
    point: Point | None


@dataclass(frozen=True, slots=True)
class DistanceBand:
    greater_than_km: float
    at_most_km: float


@dataclass(frozen=True, slots=True)
class Evidence:
    stored_cell: str | None
    country_id: str | None
    state_id: str | None
    city_id: str | None
    city_method: str | None
    land_method: str | None
    reason: str | None
    timezones: tuple[str, ...]
    source_ids: tuple[tuple[tuple[str, str], ...], ...] | None


@dataclass(frozen=True, slots=True)
class AirportRecord:
    code: str
    scheme: str
    name: str | None
    type: str | None
    municipality: str | None
    region: str | None


@dataclass(frozen=True, slots=True)
class LocodeRecord:
    code: str
    name: str | None
    name_ascii: str | None
    function: str | None
    functions: tuple[str, ...]
    region: str | None
    iata: str | None
    status: str | None


@dataclass(frozen=True, slots=True)
class PostalRecord:
    country: str
    code: str
    place_name: str | None
    accuracy: str | None
    admin1_name: str | None
    admin1_code: str | None
    admin2_name: str | None
    admin2_code: str | None
    admin3_name: str | None
    admin3_code: str | None
    source_rows: int
    chosen_by: str | None


@dataclass(frozen=True, slots=True)
class PhoneRecord:
    prefix: str
    scheme: str | None
    description: str | None
    language: str | None
    calling_code: str | None
    source_rows: int
    chosen_by: str | None


@dataclass(frozen=True, slots=True)
class IpRecord:
    ip_start: str
    ip_end: str
    country: str | None
    region: str | None
    city: str | None


Record = AirportRecord | LocodeRecord | PostalRecord | PhoneRecord | IpRecord
RECORDS: dict[str, type[Record]] = {
    "airport": AirportRecord,
    "trade_location": LocodeRecord,
    "postal": PostalRecord,
    "phone_prefix": PhoneRecord,
    "ip_range": IpRecord,
}


@dataclass(frozen=True, slots=True)
class Result:
    """A detached match; ambiguity retains fields shared by every candidate."""

    status: str
    kind: str
    match: str | None
    country: Country | None
    state: State | None
    city: City | None
    timezone: str | None
    point: Point | None
    cell: str | None
    distance_band: DistanceBand | None
    candidates: tuple["Result", ...]
    rank_basis: str | None
    evidence: Evidence | None = None
    hint: str | None = None
    timezones: tuple[str, ...] = ()
    record: Record | None = None

    @classmethod
    def from_dict(cls, value: dict[str, Any]) -> "Result":
        """Convert the native core's detached JSON tree without guessing fields."""
        data = value.copy()
        for field, kind in (
            ("country", Country),
            ("state", State),
            ("point", Point),
            ("distance_band", DistanceBand),
        ):
            if data[field] is not None:
                data[field] = kind(**data[field])
        if data["city"] is not None:
            city = data["city"].copy()
            if city["point"] is not None:
                city["point"] = Point(**city["point"])
            data["city"] = City(**city)
        data["candidates"] = tuple(map(cls.from_dict, data["candidates"]))
        data["timezones"] = tuple(data.get("timezones", ()))
        if data.get("record") is not None:
            record = data["record"].copy()
            if "functions" in record:
                record["functions"] = tuple(record["functions"])
            data["record"] = RECORDS[data["kind"]](**record)
        if data.get("evidence") is not None:
            evidence = data["evidence"].copy()
            evidence["timezones"] = tuple(evidence["timezones"])
            if evidence["source_ids"] is not None:
                evidence["source_ids"] = tuple(
                    tuple(sorted(source.items())) for source in evidence["source_ids"]
                )
            data["evidence"] = Evidence(**evidence)
        return cls(**data)

    def to_dict(self) -> dict[str, Any]:
        """Return snake_case JSON data, omitting absent record, hint and evidence."""
        data = asdict(self)
        if self.hint is None:
            del data["hint"]
        if self.timezones:
            data["timezones"] = list(self.timezones)
        else:
            del data["timezones"]
        if self.record is None:
            del data["record"]
        elif isinstance(self.record, LocodeRecord):
            data["record"]["functions"] = list(self.record.functions)
        data["candidates"] = [result.to_dict() for result in self.candidates]
        if self.evidence is None:
            del data["evidence"]
        else:
            data["evidence"]["timezones"] = list(self.evidence.timezones)
        if self.evidence is not None and self.evidence.source_ids is not None:
            data["evidence"]["source_ids"] = [
                dict(source) for source in self.evidence.source_ids
            ]
        return data


@dataclass(frozen=True, slots=True)
class TimezoneResult:
    """The IANA timezone at a point; ambiguous where zones overlap."""

    status: str
    timezone: str | None
    timezones: tuple[str, ...]
    origin: Point
    hint: str | None = None

    @classmethod
    def from_dict(cls, value: dict[str, Any]) -> "TimezoneResult":
        """Convert the native core's detached JSON tree without guessing fields."""
        return cls(
            status=value["status"],
            timezone=value["timezone"],
            timezones=tuple(value["timezones"]),
            origin=Point(**value["origin"]),
            hint=value.get("hint"),
        )

    def to_dict(self) -> dict[str, Any]:
        """Return the snake_case JSON shared with Node and the command line."""
        data = asdict(self)
        data["timezones"] = list(self.timezones)
        if self.hint is None:
            del data["hint"]
        return data


@dataclass(frozen=True, slots=True)
class NearestAirport:
    ident: str | None
    iata: str | None
    icao: str | None
    name: str | None
    type: str | None
    municipality: str | None
    country: str
    region: str | None


@dataclass(frozen=True, slots=True)
class NearestCity:
    city_id: str
    name: str
    name_en: str | None
    country: str
    kind: str
    population: int | None


@dataclass(frozen=True, slots=True)
class NearestPostal:
    country: str
    code: str
    place_name: str | None
    accuracy: str | None
    codes_at_point: int
    other_codes: tuple[str, ...]


@dataclass(frozen=True, slots=True)
class NearestItem:
    """One record and its straight-line distance; exactly one place field is set."""

    distance_km: float
    point: Point
    airport: NearestAirport | None = None
    city: NearestCity | None = None
    postal: NearestPostal | None = None

    def to_dict(self) -> dict[str, Any]:
        data = asdict(self)
        if self.postal is not None:
            data["postal"]["other_codes"] = list(self.postal.other_codes)
        return {key: value for key, value in data.items() if value is not None}


@dataclass(frozen=True, slots=True)
class Nearest:
    """The k nearest records of one kind, nearest first."""

    status: str
    kind: str
    origin: Point
    rank_basis: str
    items: tuple[NearestItem, ...]

    @classmethod
    def from_dict(cls, value: dict[str, Any]) -> "Nearest":
        """Convert the native core's detached JSON tree without guessing fields."""
        places = {
            "airport": NearestAirport,
            "city": NearestCity,
            "postal": NearestPostal,
        }
        items = []
        for item in value["items"]:
            fields: dict[str, Any] = {
                "distance_km": item["distance_km"],
                "point": Point(**item["point"]),
            }
            for key, kind in places.items():
                if key in item:
                    place = dict(item[key])
                    if key == "postal":
                        place["other_codes"] = tuple(place["other_codes"])
                    fields[key] = kind(**place)
            items.append(NearestItem(**fields))
        return cls(
            status=value["status"],
            kind=value["kind"],
            origin=Point(**value["origin"]),
            rank_basis=value["rank_basis"],
            items=tuple(items),
        )

    def to_dict(self) -> dict[str, Any]:
        """Return the snake_case JSON shared with Node and the command line."""
        return {
            "status": self.status,
            "kind": self.kind,
            "origin": asdict(self.origin),
            "rank_basis": self.rank_basis,
            "items": [item.to_dict() for item in self.items],
        }
