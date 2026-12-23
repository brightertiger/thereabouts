//! One explicit command for each input domain.
use clap::{Args, Parser, Subcommand};
use std::{collections::BTreeMap, path::PathBuf};

pub(crate) use thereabouts_cli_core::Format;

#[derive(Debug, Args)]
#[allow(clippy::struct_excessive_bools)] // Independent user-facing switches, validated by clap.
pub(crate) struct Global {
    /// Select the installed data store (overrides `THEREABOUTS_DATA`).
    #[arg(long, global = true)]
    pub data_dir: Option<PathBuf>,
    /// Choose table, JSON, NDJSON or CSV output; defaults to table on a TTY.
    #[arg(long, global=true, conflicts_with_all=["json","csv"])]
    pub format: Option<Format>,
    /// Print one pretty JSON object (a results array for batches).
    #[arg(long, global = true, conflicts_with = "csv")]
    pub json: bool,
    /// Print CSV with input columns followed by result columns.
    #[arg(long, global = true)]
    pub csv: bool,
    /// Select comma-separated result paths; omit the value to list paths.
    #[arg(long, global=true, num_args=0..=1, default_missing_value="")]
    pub fields: Option<String>,
    /// Include source and method details in JSON or CSV; tables omit evidence.
    #[arg(long, global = true)]
    pub evidence: bool,
    /// Suppress optional progress messages; keep results and errors.
    #[arg(long, global = true)]
    pub quiet: bool,
    /// Disable interactive confirmation; destructive operations need --yes.
    #[arg(long, global = true)]
    pub no_input: bool,
    /// Exit 1 when a lookup has no match (batch row errors still exit 5).
    #[arg(long, global = true)]
    pub strict: bool,
}
/// Batch input of the one-value verbs. The shared grammar has already refused a column
/// flag that does not belong to the verb, and a missing or a doubled main input.
#[derive(Clone, Debug, Args)]
pub(crate) struct Rows {
    #[arg(long)]
    pub input: Option<String>,
    #[arg(long)]
    cell_col: Option<String>,
    #[arg(long)]
    text_col: Option<String>,
    #[arg(long)]
    code_col: Option<String>,
    #[arg(long)]
    address_col: Option<String>,
    #[arg(long)]
    number_col: Option<String>,
    #[arg(long)]
    country_col: Option<String>,
    #[arg(long)]
    scheme_col: Option<String>,
    #[arg(long)]
    subdivision_col: Option<String>,
    #[arg(long)]
    series_col: Option<String>,
}
/// Column names by role, as the shared batch policy reads them.
pub(crate) type Columns = BTreeMap<String, String>;
fn columns(named: &[(&str, &Option<String>)]) -> Columns {
    named
        .iter()
        .filter_map(|(role, name)| Some(((*role).to_owned(), (*name).clone()?)))
        .collect()
}
#[derive(Debug, Parser)]
#[command(name="thereabouts", version, propagate_version=true, color=clap::ColorChoice::Never,
    disable_help_subcommand=true, about="Offline geographic context from explicitly installed data.")]
pub(crate) struct Cli {
    #[command(flatten)]
    pub global: Global,
    #[command(subcommand)]
    pub command: Option<Command>,
}
#[derive(Clone, Debug, Subcommand)]
pub(crate) enum Command {
    /// Find geographic context or read CSV/NDJSON points.
    #[command(
        override_usage = "thereabouts reverse --lat LAT --lon LON [OPTIONS]\n       thereabouts reverse FILE|- [OPTIONS]"
    )]
    Reverse {
        #[arg(conflicts_with_all=["lat","lon"])]
        file: Option<String>,
        #[arg(
            long,
            allow_hyphen_values = true,
            requires = "lon",
            required_unless_present = "file"
        )]
        lat: Option<f64>,
        #[arg(long, allow_hyphen_values = true, requires = "lat")]
        lon: Option<f64>,
        #[arg(long, requires = "file")]
        lat_col: Option<String>,
        #[arg(long, requires = "file")]
        lon_col: Option<String>,
    },
    /// Find the stored ancestor of an H3 cell.
    H3 {
        #[arg(default_value = "")]
        cell: String,
        #[command(flatten)]
        rows: Rows,
    },
    /// Finds towns and cities by name. Street addresses are not supported.
    #[command(about = "Finds towns and cities by name. Street addresses are not supported.")]
    Geocode {
        #[arg(default_value = "")]
        text: String,
        #[arg(long)]
        country: Option<String>,
        #[arg(long)]
        subdivision: Option<String>,
        #[arg(long, default_value_t=5, value_parser=clap::value_parser!(u16).range(1..=100))]
        limit: u16,
        #[arg(long, value_parser=["population"])]
        prefer: Option<String>,
        #[command(flatten)]
        rows: Rows,
    },
    /// Standardize a place to country, subdivision and city with ISO codes.
    Standardize {
        text: String,
        #[arg(long, default_value = "city", value_parser=["country", "state", "city"])]
        level: String,
        #[arg(long, default_value_t=8, value_parser=clap::value_parser!(u8).range(0..=8))]
        resolution: u8,
        #[arg(long)]
        country: Option<String>,
        #[arg(long, value_parser=["population"])]
        prefer: Option<String>,
        #[arg(long, default_value = "auto")]
        parser: String,
    },
    /// Find a postal code in one country, or in every country that uses it.
    Postal {
        #[arg(default_value = "")]
        code: String,
        #[arg(long)]
        country: Option<String>,
        #[arg(long, value_parser=clap::value_parser!(u16).range(1..=100))]
        limit: Option<u16>,
        #[command(flatten)]
        rows: Rows,
    },
    /// Find an airport by IATA/ICAO or an explicit scheme.
    Airport {
        #[arg(default_value = "")]
        code: String,
        #[arg(long, value_parser=["iata","icao","gps","local","ident"], ignore_case=true)]
        scheme: Option<String>,
        #[arg(long)]
        country: Option<String>,
        #[command(flatten)]
        rows: Rows,
    },
    /// Find a five-character country/location code.
    Locode {
        #[arg(default_value = "")]
        code: String,
        #[arg(long)]
        country: Option<String>,
        #[command(flatten)]
        rows: Rows,
    },
    /// Find published context for an IPv4 or IPv6 literal.
    Ip {
        #[arg(default_value = "")]
        address: String,
        #[command(flatten)]
        rows: Rows,
    },
    /// Find an E.164 prefix; country narrows shared calling codes.
    Phone {
        #[arg(default_value = "")]
        number: String,
        #[arg(long)]
        country: Option<String>,
        #[command(flatten)]
        rows: Rows,
    },
    /// Find registration country and series context.
    Plate {
        #[arg(default_value = "")]
        text: String,
        #[arg(long)]
        country: Option<String>,
        #[arg(long)]
        series: Option<String>,
        #[command(flatten)]
        rows: Rows,
    },
    /// Find the k nearest airports, cities or postal codes to a coordinate.
    Nearest {
        file: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        lat: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        lon: Option<f64>,
        #[arg(long)]
        lat_col: Option<String>,
        #[arg(long)]
        lon_col: Option<String>,
        #[arg(long, value_parser=["airport", "city", "postal"])]
        kind: String,
        #[arg(short = 'k', default_value_t = 3)]
        k: usize,
        #[arg(long, allow_hyphen_values = true)]
        max_km: Option<f64>,
        #[arg(long)]
        country: Option<String>,
        #[arg(long = "airport-type")]
        airport_type: Vec<String>,
        #[arg(long)]
        min_population: Option<u64>,
    },
    /// Find the IANA timezone at a coordinate, on land or at sea.
    Timezone {
        file: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        lat: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        lon: Option<f64>,
        #[arg(long)]
        lat_col: Option<String>,
        #[arg(long)]
        lon_col: Option<String>,
    },
    /// Explicitly manage installed data.
    Data {
        #[command(subcommand)]
        operation: Data,
    },
    /// Report active pack identities and capabilities.
    Info,
    /// Serve current lookup verbs through the optional Python MCP host.
    Mcp,
}
#[derive(Clone, Debug, Subcommand)]
pub(crate) enum Data {
    #[command(disable_version_flag = true)]
    Install {
        #[arg(required=true, num_args=1..)]
        packs: Vec<String>,
        #[arg(long = "version")]
        version: Option<String>,
        #[arg(long = "from")]
        source: Option<String>,
        #[arg(long)]
        yes: bool,
    },
    List {
        #[arg(long)]
        remote: bool,
    },
    Verify {
        #[arg(long)]
        full: bool,
    },
    Remove {
        pack: String,
        #[arg(long)]
        yes: bool,
    },
    Path,
    Update {
        #[arg(long, conflicts_with = "prune")]
        check: bool,
        #[arg(long, requires = "check")]
        exit_code: bool,
        #[arg(long)]
        prune: bool,
        #[arg(long)]
        yes: bool,
    },
    Prune {
        #[arg(long)]
        yes: bool,
    },
}
impl Command {
    /// The verb, file and named columns of a batch, or None for one lookup.
    pub fn batch(&self) -> Option<(&'static str, &str, Columns)> {
        let (verb, rows) = match self {
            Self::Reverse {
                file,
                lat_col,
                lon_col,
                ..
            } => {
                let named = columns(&[("lat", lat_col), ("lon", lon_col)]);
                return Some(("reverse", file.as_deref()?, named));
            }
            Self::Nearest {
                file,
                lat_col,
                lon_col,
                ..
            } => {
                let named = columns(&[("lat", lat_col), ("lon", lon_col)]);
                return Some(("nearest", file.as_deref()?, named));
            }
            Self::Timezone {
                file,
                lat_col,
                lon_col,
                ..
            } => {
                let named = columns(&[("lat", lat_col), ("lon", lon_col)]);
                return Some(("timezone", file.as_deref()?, named));
            }
            Self::H3 { rows, .. } => ("h3", rows),
            Self::Geocode { rows, .. } => ("geocode", rows),
            Self::Postal { rows, .. } => ("postal", rows),
            Self::Airport { rows, .. } => ("airport", rows),
            Self::Locode { rows, .. } => ("locode", rows),
            Self::Ip { rows, .. } => ("ip", rows),
            Self::Phone { rows, .. } => ("phone", rows),
            Self::Plate { rows, .. } => ("plate", rows),
            _ => return None,
        };
        let named = columns(&[
            ("cell", &rows.cell_col),
            ("text", &rows.text_col),
            ("code", &rows.code_col),
            ("address", &rows.address_col),
            ("number", &rows.number_col),
            ("country", &rows.country_col),
            ("scheme", &rows.scheme_col),
            ("subdivision", &rows.subdivision_col),
            ("series", &rows.series_col),
        ]);
        Some((verb, rows.input.as_deref()?, named))
    }
    /// This command for one batch row: its main input, and its context where the row has
    /// any. The command's own flags stay as the default for empty cells.
    pub fn at(&self, value: &str, context: &Columns) -> Self {
        let mut row = self.clone();
        let (main, options) = match &mut row {
            Self::H3 { cell, .. } => (cell, vec![]),
            Self::Ip { address, .. } => (address, vec![]),
            Self::Geocode {
                text,
                country,
                subdivision,
                ..
            } => (
                text,
                vec![("country", country), ("subdivision", subdivision)],
            ),
            Self::Postal { code, country, .. } | Self::Locode { code, country, .. } => {
                (code, vec![("country", country)])
            }
            Self::Airport {
                code,
                scheme,
                country,
                ..
            } => (code, vec![("scheme", scheme), ("country", country)]),
            Self::Phone {
                number, country, ..
            } => (number, vec![("country", country)]),
            Self::Plate {
                text,
                country,
                series,
                ..
            } => (text, vec![("country", country), ("series", series)]),
            _ => return row,
        };
        value.clone_into(main);
        for (role, option) in options {
            if let Some(cell) = context.get(role) {
                *option = Some(cell.clone());
            }
        }
        row
    }
}
