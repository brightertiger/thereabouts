//! Test hosts never inherit the user's store or release service.
#![allow(dead_code, clippy::unwrap_used, clippy::indexing_slicing)]
use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufRead, Cursor},
    path::Path,
};
use thereabouts_cli::{io::Io, store};
use thereabouts_core::format::manifest;

#[derive(Default)]
pub struct Host {
    pub out: String,
    pub err: String,
    pub input: Cursor<Vec<u8>>,
    pub env: BTreeMap<String, String>,
    pub tty: bool,
    /// Waits requested before a download resumed, in milliseconds; tests never sleep.
    pub pauses: Vec<u128>,
}
impl Host {
    pub fn new(root: &Path) -> Self {
        Self {
            env: BTreeMap::from([
                (
                    "THEREABOUTS_DATA".into(),
                    root.to_string_lossy().into_owned(),
                ),
                ("NO_COLOR".into(), "1".into()),
            ]),
            ..Self::default()
        }
    }
    pub fn run(&mut self, args: &[&str]) -> i32 {
        self.out.clear();
        self.err.clear();
        let args = std::iter::once("thereabouts")
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        thereabouts_cli::run(&args, self)
    }
}
impl Io for Host {
    fn temporary(&mut self) -> io::Result<Box<dyn thereabouts_cli::io::Temporary>> {
        thereabouts_cli::io::SystemIo.temporary()
    }
    fn read_line(&mut self, line: &mut String) -> io::Result<usize> {
        self.input.read_line(line)
    }
    fn stdout(&mut self, value: &str) -> io::Result<()> {
        self.out.push_str(value);
        Ok(())
    }
    fn stderr(&mut self, value: &str) -> io::Result<()> {
        self.err.push_str(value);
        Ok(())
    }
    fn env(&self, key: &str) -> Option<String> {
        self.env.get(key).cloned()
    }
    fn stdin_tty(&self) -> bool {
        self.tty
    }
    fn stdout_tty(&self) -> bool {
        self.tty
    }
    fn stderr_tty(&self) -> bool {
        self.tty
    }
    fn pause(&mut self, delay: std::time::Duration) {
        self.pauses.push(delay.as_millis());
    }
}
pub fn install(root: &Path, families: &[&str]) {
    let mut pin = store::Active::default();
    for family in families {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../tests/fixtures/packs/{family}-sample"));
        let info = manifest::read(&source).unwrap();
        pin.data_version = info.data_version;
        let relative = format!("packs/{family}/{}", pin.data_version);
        let target = root.join(&relative);
        fs::create_dir_all(&target).unwrap();
        for name in
            std::iter::once("manifest.json").chain(info.files.iter().map(|f| f.path.as_str()))
        {
            let dest = target.join(name);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::copy(source.join(name), dest).unwrap();
        }
        pin.packs.insert(
            (*family).into(),
            store::Pointer {
                path: relative,
                manifest_sha256: manifest::digest(&target.join("manifest.json")).unwrap(),
            },
        );
    }
    store::activate(root, &pin).unwrap();
}

pub fn release(root: &Path) {
    releases(root, &["phone-sample"]);
}
/// A release directory holding each fixture pack, by name or path, under its own data version.
pub fn releases(root: &Path, packs: &[&str]) {
    fs::create_dir_all(root).unwrap();
    let mut index = serde_json::json!({"format":3,"datasets":{}});
    for name in packs {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/packs")
            .join(name);
        let info = manifest::read(&source).unwrap();
        let archive = format!("{}.tar.zst", source.file_name().unwrap().to_string_lossy());
        let created = thereabouts_cli_core::archive::create(&source, &root.join(&archive)).unwrap();
        index["datasets"][info.data_version]["packs"][info.family] = serde_json::json!({
            "url":archive,"size":created.size,"sha256":created.sha256,
            "unpacked_size":created.unpacked_size,"format_minor":2
        });
    }
    fs::write(root.join("index.json"), serde_json::to_vec(&index).unwrap()).unwrap();
}
