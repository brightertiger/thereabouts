//! Install, update and prune wording, with the retry policy; native and Node share it.
use serde::Deserialize;
use std::fmt;

/// Waits before a dropped download resumes; one failure more than this gives up.
pub const RETRY_DELAYS_MS: [u64; 4] = [1_000, 2_000, 4_000, 8_000];
/// An attempt that gained this much starts the retry count again.
pub const RETRY_RESET_BYTES: u64 = 1024 * 1024;
/// Shortest interval between redraws of the progress line on a terminal.
pub const REDRAW_MS: u64 = 100;
/// `data update --check --exit-code` exits with this when a newer release is available.
pub const UPDATE_AVAILABLE_EXIT: i32 = 10;

/// What a lookup says when its data is absent. `timezone` has two ways forward; every
/// other family has one.
#[must_use]
pub fn missing(family: &str) -> String {
    if family == "timezone" {
        return "timezone data is not installed. Install one of:\nthereabouts data install core      # answers on land, in every release\nthereabouts data install timezone  # small, also covers open water".into();
    }
    format!("{family} data is not installed. Install it with:\nthereabouts data install {family}")
}
/// One removable item of a store, by its store-relative path.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Unused {
    /// `version`, `incomplete`, `download` or `staging`.
    pub kind: String,
    /// Store-relative path with `/` separators.
    pub path: String,
    /// Bytes held on disk.
    pub bytes: u64,
}
/// Something an install, update or prune tells the user on standard error.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// What the command is about to transfer and store.
    Plan {
        /// Families, or `dataset`.
        names: Vec<String>,
        /// The version being installed.
        version: String,
        /// The active version an update replaces.
        from: Option<String>,
        /// Bytes still to download.
        download: u64,
        /// Bytes the unpacked copy needs.
        unpacked: u64,
    },
    /// A transfer starts, away from a terminal.
    Download {
        /// Pack or archive name.
        name: String,
        /// Complete size.
        total: u64,
        /// Bytes kept from an earlier attempt.
        offset: u64,
    },
    /// The live line of a transfer on a terminal.
    Transfer {
        /// Pack or archive name.
        name: String,
        /// Bytes on disk.
        done: u64,
        /// Complete size.
        total: u64,
        /// Current rate; zero while unknown.
        per_second: u64,
    },
    /// The archive digest is being checked.
    Verify {
        /// Pack or archive name.
        name: String,
    },
    /// The archive is being expanded.
    Unpack {
        /// Pack or archive name.
        name: String,
        /// Expanded size.
        bytes: u64,
    },
    /// Unpacked or already installed files are being checked.
    Check {
        /// Pack name, or `dataset`.
        name: String,
    },
    /// A dropped transfer will resume.
    Retry {
        /// Pack or archive name.
        name: String,
        /// What went wrong.
        detail: String,
        /// Wait before the next attempt.
        delay_ms: u64,
    },
    /// The release API refused the token; the public download is tried instead.
    Rejected {
        /// Environment variable that supplied the token.
        variable: String,
        /// HTTP status of the refusal.
        status: u16,
    },
    /// A newer release exists but cannot replace every installed family.
    Skipped {
        /// The newer version.
        version: String,
        /// Installed families it has no usable pack for.
        missing: Vec<String>,
        /// The version kept, or moved to when `moves` is set.
        target: String,
        /// Whether an intermediate release is used instead.
        moves: bool,
    },
    /// Everything a prune would delete.
    Unused {
        /// Removable items.
        items: Vec<Unused>,
    },
}
/// Decimal units, as download pages and file managers show them.
#[must_use]
pub fn size(bytes: u64) -> String {
    for (unit, name) in [(1_000_000_000, "GB"), (1_000_000, "MB"), (1_000, "KB")] {
        if bytes >= unit {
            let tenths = (bytes.saturating_mul(10) + unit / 2) / unit;
            return if tenths < 100 {
                format!("{}.{} {name}", tenths / 10, tenths % 10)
            } else {
                format!("{} {name}", (bytes + unit / 2) / unit)
            };
        }
    }
    format!("{bytes} bytes")
}
impl fmt::Display for Event {
    #[allow(clippy::too_many_lines)] // One arm per event.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plan {
                names,
                version,
                from,
                download,
                unpacked,
            } => {
                let names = names.join(", ");
                match from {
                    Some(from) => write!(f, "Updating {names} from {from} to {version}")?,
                    None => write!(f, "Installing {names} {version}")?,
                }
                if *unpacked == 0 {
                    return f.write_str(": already on disk");
                }
                write!(
                    f,
                    ": {} to download, {} unpacked",
                    size(*download),
                    size(*unpacked)
                )?;
                if from.is_some() {
                    f.write_str("; the old version stays until it is pruned")?;
                }
                Ok(())
            }
            Self::Download {
                name,
                total,
                offset: 0,
            } => write!(f, "{name}: downloading {}", size(*total)),
            Self::Download {
                name,
                total,
                offset,
            } => write!(
                f,
                "{name}: downloading {}, resuming at {}",
                size(*total),
                size(*offset)
            ),
            Self::Transfer {
                name,
                done,
                total,
                per_second,
            } => {
                let percent = done.saturating_mul(100) / (*total).max(1);
                write!(
                    f,
                    "{name}: {} of {} ({percent}%)",
                    size(*done),
                    size(*total)
                )?;
                if *per_second > 0 {
                    write!(f, ", {}/s", size(*per_second))?;
                }
                Ok(())
            }
            Self::Verify { name } => write!(f, "{name}: verifying"),
            Self::Unpack { name, bytes } => write!(f, "{name}: unpacking {}", size(*bytes)),
            Self::Check { name } => write!(f, "{name}: verifying the installed files"),
            Self::Retry {
                name,
                detail,
                delay_ms,
            } => write!(
                f,
                "{name}: download interrupted ({detail}); resuming in {} s",
                delay_ms / 1000
            ),
            Self::Rejected { variable, status } => write!(
                f,
                "The token in {variable} was refused (HTTP {status}); trying the public download without it. Replace or unset {variable}."
            ),
            Self::Skipped {
                version,
                missing,
                target,
                moves,
            } => write!(
                f,
                "Release {version} is newer but has no pack this client can use for: {}. {} {target}.",
                missing.join(", "),
                if *moves {
                    "The newest release with every installed family is"
                } else {
                    "Staying on"
                }
            ),
            Self::Unused { items } => {
                f.write_str("Not in use:")?;
                for item in items {
                    let what = match item.kind.as_str() {
                        "version" => "inactive version",
                        "incomplete" => "incomplete version",
                        "download" => "partial download",
                        _ => "unfinished unpacking",
                    };
                    write!(f, "\n  {:>9}  {what}  {}", size(item.bytes), item.path)?;
                }
                write!(f, "\nTotal: {}", size(items.iter().map(|i| i.bytes).sum()))
            }
        }
    }
}
/// Whole calendar months from a `YYYY.MM` data version to now (UTC). None when the
/// version is not a date, or lies in the future.
#[must_use]
pub fn age_months(version: &str, now_ms: u64) -> Option<u64> {
    let mut parts = version.split('.');
    let year = parts.next().filter(|p| p.len() == 4)?.parse::<u64>().ok()?;
    let month = parts.next()?.parse::<u64>().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    // Civil date from days since 1970-01-01, counting years from March of year 0.
    let days = now_ms / 86_400_000 + 719_468;
    let of_era = days % 146_097;
    let years = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * years + years / 4 - years / 100);
    let shifted = (5 * of_year + 2) / 153;
    let march_based = (days / 146_097 * 400 + years) * 12 + shifted;
    // Month 0 of the shifted year is March, so January 0 is ten months earlier.
    (march_based + 2).checked_sub(year * 12 + month - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sizes_and_ages_read_as_a_person_expects() {
        for (bytes, text) in [
            (999, "999 bytes"),
            (1_250, "1.3 KB"),
            (460_400_000, "460 MB"),
            (2_900_000_000, "2.9 GB"),
        ] {
            assert_eq!(size(bytes), text);
        }
        // 2026-12-31T23:59:59Z, then one second later, then 2028-02-29.
        assert_eq!(age_months("2026.10", 1_798_761_599_000), Some(2));
        assert_eq!(age_months("2026.10", 1_798_761_600_000), Some(3));
        assert_eq!(age_months("2026.10", 1_835_395_200_000), Some(16));
        assert_eq!(age_months("2027.1", 1_798_761_599_000), None);
        assert_eq!(age_months("synthetic", 1_798_761_600_000), None);
    }
}
