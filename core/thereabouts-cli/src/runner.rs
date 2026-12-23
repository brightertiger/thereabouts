//! Parse once, resolve data explicitly, and stream detached public results.
use crate::{
    args::{Cli, Command, Format},
    batch, data,
    error::{Error, Result},
    io::Io,
    query,
    render::{self, Renderer},
    store,
};
use clap::Parser;
use thereabouts_cli_core::grammar;

/// Execute argv including its program name. Help and version never touch data.
pub fn run(argv: &[String], io: &mut dyn Io) -> i32 {
    let parsed = match grammar::parse(argv.get(1..).unwrap_or_default()) {
        Ok(parsed) => parsed,
        Err(error) => {
            let _ = io.stderr(&format!("{error}\n"));
            return error.exit_code();
        }
    };
    if parsed.help
        || parsed.command.is_empty()
            && !parsed.version
            && parsed
                .options
                .get("fields")
                .and_then(serde_json::Value::as_str)
                != Some("")
    {
        return match grammar::help(&parsed.command) {
            Ok(text) => {
                if parsed.help {
                    io.stdout(&text).map_or(2, |()| 0)
                } else {
                    let _ = io.stderr(&text);
                    2
                }
            }
            Err(error) => {
                let _ = io.stderr(&format!("{error}\n"));
                error.exit_code()
            }
        };
    }
    if parsed.version {
        return io
            .stdout(concat!("thereabouts ", env!("CARGO_PKG_VERSION"), "\n"))
            .map_or(2, |()| 0);
    }
    if parsed
        .options
        .get("fields")
        .and_then(serde_json::Value::as_str)
        == Some("")
    {
        return io
            .stdout(&format!("{}\n", render::FIELDS.join("\n")))
            .map_or(2, |()| 0);
    }
    let cli = match Cli::try_parse_from(&parsed.argv) {
        Ok(cli) => cli,
        Err(error) => {
            let _ = io.stderr(&format!("{error}"));
            return 2;
        }
    };
    match execute(&cli, io) {
        Ok(code) => code,
        Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::BrokenPipe => 0,
        Err(Error::Missing(family)) => {
            let _ = io.stderr(&format!(
                "{}\n",
                thereabouts_cli_core::lifecycle::missing(&family)
            ));
            3
        }
        Err(error) => {
            let _ = io.stderr(&format!("{error}\n"));
            error.exit_code()
        }
    }
}
/// Tables leave out an update's `skipped` field: standard error already says it, and
/// the column would not fit 80 columns.
fn tabled(mut value: serde_json::Value, format: Format) -> serde_json::Value {
    if format == Format::Table
        && let Some(fields) = value.as_object_mut()
    {
        fields.remove("skipped");
    }
    value
}
fn execute(cli: &Cli, io: &mut dyn Io) -> Result<i32> {
    if cli.global.fields.as_deref() == Some("") {
        io.stdout(&format!("{}\n", render::FIELDS.join("\n")))?;
        return Ok(0);
    }
    let Some(command) = &cli.command else {
        io.stderr(&grammar::help("")?)?;
        return Ok(2);
    };
    let fields = render::fields(cli.global.fields.as_deref())?;
    let format = cli.global.format.unwrap_or_else(|| {
        if cli.global.json {
            Format::Json
        } else if cli.global.csv {
            Format::Csv
        } else if io.stdout_tty() {
            Format::Table
        } else {
            Format::Ndjson
        }
    });
    let root = store::directory(cli.global.data_dir.as_deref(), io)?;
    let root = if root.is_absolute() {
        root
    } else {
        std::env::current_dir()?.join(root)
    };
    let mut renderer = Renderer::new(format, false);
    if let Some(fields) = &fields {
        renderer.columns(fields.clone());
    }
    let (value, exit) = match command {
        Command::Data { operation } => data::run(operation, &root, &cli.global, io)?,
        Command::Info => (data::info(&root)?, 0),
        Command::Standardize { .. } => {
            return crate::standardize::run(command, &root, &cli.global, format, io);
        }
        Command::Nearest { .. } => {
            return crate::nearest::run(command, &root, &cli.global, format, io);
        }
        Command::Timezone { .. } => {
            return crate::timezone::run(command, &root, &cli.global, format, io);
        }
        Command::Mcp => {
            // A native host may supply its own MCP bridge; Python owns the optional SDK.
            return io.mcp(&root);
        }
        command => {
            let (pack, path) = query::open(&root, command)?;
            let family = query::family(command).unwrap_or("core");
            if let Some(source) = command.batch() {
                let evidence = cli.global.evidence;
                let mut lookup = |row: &batch::Query| {
                    let answer = match row {
                        batch::Query::Point(lat, lon) => pack.reverse(*lat, *lon, evidence)?,
                        batch::Query::Text(value, context) => {
                            query::run(&pack, &command.at(value, context), evidence)?
                        }
                    };
                    Ok(batch::Answer::Place(Box::new(answer)))
                };
                return batch::run(source, &mut lookup, &cli.global, format, io)
                    .map_err(|e| e.at_pack(&path, family));
            }
            let answer = query::run(&pack, command, cli.global.evidence)
                .map_err(|e| e.at_pack(&path, family))?;
            let exit = thereabouts_cli_core::exit(answer.status, cli.global.strict);
            (
                render::select(&serde_json::to_value(answer)?, fields.as_deref()),
                exit,
            )
        }
    };
    if matches!(format, Format::Table | Format::Csv)
        && let Some(packs) = value.get("packs").and_then(serde_json::Value::as_array)
    {
        for pack in packs {
            let row = if matches!(command, Command::Info) {
                serde_json::json!({
                    "family":pack["family"],"data_version":pack["data_version"],
                    "age_months":pack["age_months"],
                    "format_minor":pack.get("format_minor").cloned().unwrap_or(serde_json::json!(0)),
                    "client_version":env!("CARGO_PKG_VERSION"),
                    "attribution":pack["attribution"],
                })
            } else {
                pack.clone()
            };
            renderer.row(&row, io)?;
        }
        if packs.is_empty() && format == Format::Table {
            io.stdout("No installed packs\n")?;
        }
    } else {
        renderer.row(&tabled(value, format), io)?;
    }
    renderer.finish(io)?;
    Ok(exit)
}
