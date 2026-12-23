import {
  Geocoder,
  reverse,
  Result,
  Standard,
  Nearest,
  TimezoneResult,
  DataNotInstalledError,
} from "thereabouts";
async function examples(): Promise<void> {
  const geo = await Geocoder.open({ dataDir: "/packs" });
  const answers: Result[] = [
    await geo.reverse({ lat: 48.85, lon: 2.35 }),
    await geo.fromH3("881fb46625fffff"),
    await geo.postal("75001", { country: "FR" }),
    await geo.airport("CDG", { scheme: "iata" }),
    await geo.locode("FRPAR"),
    await geo.phone("+33123456789"),
    await geo.ip("8.8.8.8"),
    await geo.plate("AB-123-CD", { country: "FR" }),
    await geo.geocode("Paris", { country: "FR", prefer: "population" }),
  ];
  for await (const answer of geo.reverseMany([{ lat: 1, lon: 2 }]))
    answers.push(answer);
  const anywhere = await geo.postal("75001", { limit: 10 });
  const record = anywhere.candidates[0]?.record;
  if (record && "place_name" in record)
    console.log(record.place_name, record.source_rows, record.chosen_by);
  const result: Result = await reverse({ lat: 1, lon: 2 });
  // @ts-expect-error detached results are immutable
  result.status = "matched";
  // @ts-expect-error coordinates must be named
  await geo.reverse(1, 2);
  // @ts-expect-error unnamed pairs are not a batch input
  geo.reverseMany([[1, 2]]);
  // @ts-expect-error explicit airport schemes are enumerated
  await geo.airport("CDG", { scheme: "auto" });
  const standard: Standard = await geo.standardize("Houston TX", {
    level: "state",
    parser: (text: string) => [["city", text]] as const,
  });
  void standard.standard.subdivision?.iso_3166_2;
  for await (const s of geo.standardizeMany(["Paris", null], { parser: null }))
    void s.status;
  // @ts-expect-error levels are enumerated
  await geo.standardize("Paris", { level: "street" });
  const near: Nearest = await geo.nearest({
    lat: 48.85,
    lon: 2.35,
    kind: "airport",
    k: 2,
    airportTypes: ["large_airport"],
  });
  void near.items[0]?.airport?.iata;
  const others: readonly string[] | undefined =
    near.items[0]?.postal?.other_codes;
  void others;
  // @ts-expect-error kinds are enumerated
  await geo.nearest({ lat: 1, lon: 2, kind: "port" });
  const zone: TimezoneResult = await geo.timezone({ lat: 0, lon: -30 });
  void zone.timezones.length;
  const error: Error = new DataNotInstalledError();
  void error;
  void answers;
  await geo[Symbol.asyncDispose]();
  await using scoped = await Geocoder.open({ dataDir: "/packs" });
  await scoped.reverse({ lat: 1, lon: 2 });
}
void examples;
