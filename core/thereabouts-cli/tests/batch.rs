//! Batch files answer each row exactly as the scalar verb does.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod support;
use serde_json::{Map, Value};
use std::{fmt::Write, fs, io::Cursor, path::Path};
use support::{Host, install};

type Case<'a> = (&'a str, &'a str, &'a [&'a str], &'a [&'a [&'a str]]);
fn store(root: &Path) -> Host {
    install(
        root,
        &[
            "core", "postal", "airports", "locode", "phone", "ip", "plates",
        ],
    );
    Host::new(root)
}
fn rows(host: &Host) -> Vec<Value> {
    host.out
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}
/// The result part of a batch row, without the fields a scalar result omits when empty.
fn result(row: &Value) -> Map<String, Value> {
    row.as_object()
        .unwrap()
        .iter()
        .filter_map(|(k, v)| Some((k.strip_prefix("thereabouts_")?.to_owned(), v.clone())))
        .filter(|(k, v)| !["hint", "record", "timezones"].contains(&k.as_str()) || !v.is_null())
        .collect()
}

#[test]
fn every_text_verb_reads_a_file_and_answers_each_row_as_one_lookup() {
    let temp = tempfile::tempdir().unwrap();
    let mut host = store(temp.path());
    let file = temp.path().join("rows.csv");
    let file = file.to_str().unwrap();
    // verb, main column flag, context roles, then one row per line: main value, contexts.
    let cases: &[Case] = &[
        ("h3", "cell", &[], &[&["881fb46625fffff"], &["bad"]]),
        (
            "geocode",
            "text",
            &["country", "subdivision"],
            &[
                &["Paris", "FR", ""],
                &["Paris", "", ""],
                &["Paris", "FR", "XX"],
            ],
        ),
        (
            "postal",
            "code",
            &["country"],
            &[&["75001", "FR"], &["1000", "BE"], &["1000", "Belgium"]],
        ),
        (
            "airport",
            "code",
            &["scheme", "country"],
            &[
                &["CDG", "", ""],
                &["CDG", "IATA", "FR"],
                &["CDG", "road", ""],
            ],
        ),
        (
            "locode",
            "code",
            &["country"],
            &[&["BEANR", ""], &["ANR", "BE"], &["ANR", ""]],
        ),
        ("ip", "address", &[], &[&["8.8.8.8"], &["1.6.0.0"], &["x"]]),
        (
            "phone",
            "number",
            &["country"],
            &[&["+3225551234", ""], &["+3225551234", "US"], &["12", "BE"]],
        ),
        (
            "plate",
            "text",
            &["country", "series"],
            &[&["AB-123-CD", "FR", ""], &["1-ABC-123", "", ""]],
        ),
    ];
    for (verb, main, context, lines) in cases {
        let mut args = vec![
            "--input".into(),
            file.into(),
            format!("--{main}-col=In put"),
        ];
        let mut csv = String::from("id,In put");
        for role in *context {
            args.push(format!("--{role}-col=my_{role}"));
            write!(csv, ",my_{role}").unwrap();
        }
        for (id, line) in lines.iter().enumerate() {
            write!(csv, "\n{id},{}", line.join(",")).unwrap();
        }
        fs::write(file, csv).unwrap();
        let args: Vec<&str> = std::iter::once(*verb)
            .chain(args.iter().map(String::as_str))
            .collect();
        let code = host.run(&args);
        let batch = rows(&host);
        assert_eq!(batch.len(), lines.len(), "{verb}: {}", host.err);
        let mut failed = false;
        for (id, line) in lines.iter().enumerate() {
            assert_eq!(batch[id]["id"], id.to_string());
            assert_eq!(batch[id]["In put"], line[0]);
            let answer = result(&batch[id]);
            failed |= answer["status"] == "invalid_input";
            let flags: Vec<String> = context
                .iter()
                .zip(&line[1..])
                .filter(|(_, v)| !v.is_empty())
                .map(|(role, v)| format!("--{role}={v}"))
                .collect();
            let mut scalar = vec![*verb, line[0]];
            scalar.extend(flags.iter().map(String::as_str));
            host.run(&scalar);
            if host.out.is_empty() {
                // The scalar grammar refuses the flag; in a file only that row fails.
                assert_eq!(answer["status"], "invalid_input", "{verb} {line:?}");
            } else {
                assert_eq!(Value::Object(answer), rows(&host)[0], "{verb} {line:?}");
            }
        }
        assert_eq!(code, if failed { 5 } else { 0 }, "{verb}");
    }
}

#[test]
fn context_defaults_ndjson_keys_and_input_errors() {
    let temp = tempfile::tempdir().unwrap();
    let mut host = store(temp.path());
    let countries = |host: &Host| -> Vec<Value> {
        rows(host)
            .iter()
            .map(|r| r["thereabouts_country.code"].clone())
            .collect()
    };
    let fields = ["--fields", "country.code,hint"];
    // --country fills empty cells; the code column is found by its own name.
    host.input = Cursor::new(b"code,cc\n75001,\n1000,BE\n".to_vec());
    let base = ["postal", "--input", "-", "--country-col", "cc"];
    assert_eq!(
        host.run(&[&base[..], &["--country", "FR"], &fields].concat()),
        0,
        "{}",
        host.err
    );
    assert_eq!(countries(&host), ["FR", "BE"]);
    // The same flags name NDJSON keys. A number is refused: its zeros may be gone.
    host.input = Cursor::new(
        b"{\"code\":\"75001\",\"cc\":\"FR\"}\n{\"code\":1000,\"cc\":\"BE\"}\n{\"cc\":\"BE\"}\n"
            .to_vec(),
    );
    assert_eq!(host.run(&[&base[..], &fields].concat()), 5);
    assert_eq!(
        countries(&host),
        [Value::from("FR"), Value::Null, Value::Null]
    );
    let hint = &rows(&host)[1]["thereabouts_hint"];
    assert_eq!(hint, "Key code must be a JSON string");
    // CSV output keeps one header although the first row is a miss without a hint.
    host.input = Cursor::new(b"ip\n0.0.0.0\n8.8.8.8\nx\n".to_vec());
    assert_eq!(host.run(&["ip", "--input=-", "--csv"]), 5, "{}", host.err);
    assert_eq!(
        csv::Reader::from_reader(host.out.as_bytes())
            .records()
            .count(),
        3
    );

    for (args, message) in [
        (vec!["ip", "8.8.8.8", "--input", "-"], "not both"),
        (
            vec!["ip", "8.8.8.8", "--address-col", "x"],
            "requires --input",
        ),
        (
            vec!["ip", "--input", "-", "--country-col", "x"],
            "Unknown option",
        ),
        (
            vec!["ip", "--input", "-", "--address-col", "gone"],
            "no column gone",
        ),
        (vec!["ip", "--input", "-"], "--address-col"),
    ] {
        host.input = Cursor::new(b"id,host\n1,8.8.8.8\n".to_vec());
        assert_eq!(host.run(&args), 2, "{args:?}");
        assert!(host.err.contains(message), "{args:?}: {}", host.err);
        assert_eq!(host.out, "");
    }
}

#[test]
fn nearest_reads_a_file_of_coordinates() {
    let temp = tempfile::tempdir().unwrap();
    install(temp.path(), &["nearest"]);
    let mut host = Host::new(temp.path());
    let input = b"id,north,east\na,48.8566,2.3522\nb,0,-160\nc,95,0\nd,,1\n";
    let args = [
        "nearest",
        "-",
        "--lat-col",
        "north",
        "--lon-col",
        "east",
        "--kind",
        "airport",
        "-k",
        "2",
        "--max-km",
        "50",
    ];
    host.input = Cursor::new(input.to_vec());
    assert_eq!(host.run(&args), 5, "{}", host.err);
    let batch = rows(&host);
    let statuses: Vec<_> = batch.iter().map(|r| &r["thereabouts_status"]).collect();
    assert_eq!(
        statuses,
        ["matched", "not_found", "invalid_input", "invalid_input"]
    );
    let items = batch[0]["thereabouts_items"].as_array().unwrap().len();
    assert_eq!(items, 2);
    let scalar = [
        "nearest", "--lat", "48.8566", "--lon", "2.3522", "--kind", "airport", "-k", "2",
        "--max-km", "50",
    ];
    assert_eq!(host.run(&scalar), 0);
    assert_eq!(Value::Object(result(&batch[0])), rows(&host)[0]);

    // CSV: one row per item, input columns repeated, one row for a point without items.
    host.input = Cursor::new(input.to_vec());
    assert_eq!(host.run(&[&args[..], &["--csv"]].concat()), 5);
    let mut csv = csv::Reader::from_reader(host.out.as_bytes());
    assert_eq!(&csv.headers().unwrap()[4], "thereabouts_rank");
    let ids: Vec<String> = csv.records().map(|r| r.unwrap()[0].to_owned()).collect();
    assert_eq!(ids, ["a", "a", "b", "c", "d"]);
    host.input = Cursor::new(input.to_vec());
    assert_eq!(host.run(&[&args[..], &["--format", "table"]].concat()), 5);
    assert!(host.out.contains("hint: "), "{}", host.err);
    assert_eq!(host.run(&["nearest", "-"]), 2);
    assert!(host.err.contains("--kind"));
}

#[test]
fn postal_files_need_no_country_and_columns_follow_the_verb() {
    let temp = tempfile::tempdir().unwrap();
    let mut host = store(temp.path());
    let header = |host: &Host| host.out.lines().next().unwrap().to_owned();
    // The first row is a miss, so nothing in it hints at a record.
    let codes = b"code\nZZZZZ9\n75001\n744301\n";
    host.input = Cursor::new(codes.to_vec());
    assert_eq!(host.run(&["postal", "--input", "-"]), 0, "{}", host.err);
    let batch = rows(&host);
    assert_eq!(batch[0]["thereabouts_record"], Value::Null);
    let ambiguous = batch
        .iter()
        .find(|r| r["thereabouts_status"] == "ambiguous")
        .unwrap();
    let candidates = ambiguous["thereabouts_candidates"].as_array().unwrap();
    assert!(candidates.len() > 1);
    assert!(candidates.iter().all(|c| c["record"]["code"].is_string()));
    host.input = Cursor::new(codes.to_vec());
    assert_eq!(
        host.run(&["postal", "--input", "-", "--csv", "--limit", "1"]),
        0
    );
    assert!(header(&host).contains(",thereabouts_record,"));
    host.input = Cursor::new(codes.to_vec());
    host.env.insert("COLUMNS".into(), "120".into());
    assert_eq!(
        host.run(&["postal", "--input", "-", "--format", "table"]),
        0
    );
    assert!(header(&host).contains("record"), "{}", host.out);
    // Verbs without source records keep their header.
    for (args, input) in [
        (vec!["reverse", "-"], "lat,lon\n48.8566,2.3522\n"),
        (vec!["geocode", "--input", "-"], "text\nParis\n"),
    ] {
        host.input = Cursor::new(input.as_bytes().to_vec());
        host.run(&[&args[..], &["--csv"]].concat());
        assert!(!header(&host).contains("record"), "{args:?}");
    }
}

#[test]
fn a_blank_line_in_a_one_column_file_is_a_row() {
    let temp = tempfile::tempdir().unwrap();
    let mut host = store(temp.path());
    // The blank line inside the quoted cell belongs to that cell.
    host.input = Cursor::new(b"code\r\n75001\r\n\r\n\"75\n\n001\"\n1000\n\n".to_vec());
    assert_eq!(host.run(&["postal", "--input", "-"]), 5, "{}", host.err);
    let batch = rows(&host);
    let codes: Vec<_> = batch.iter().map(|r| &r["code"]).collect();
    assert_eq!(codes, ["75001", "", "75\n\n001", "1000", ""]);
    assert_eq!(batch[1]["thereabouts_status"], "invalid_input");
    assert_eq!(
        batch[1]["thereabouts_hint"],
        "Column code is empty in the row ending on line 3"
    );
    assert_eq!(batch[3]["thereabouts_status"], "matched");
}
