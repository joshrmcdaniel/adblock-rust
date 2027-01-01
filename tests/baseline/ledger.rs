// Each reviewed input has one record per physical line. Assign IDs before
// decoding. Keep them attached through preparation and actual consumption.
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::io::Write;

#[derive(Clone, Copy)]
pub struct Fixture {
    pub path: &'static str,
    pub count: usize,
    pub header: Option<&'static str>,
}

pub const REQUESTS: Fixture = Fixture {
    path: "data/requests.json",
    count: 242_945,
    header: None,
};
pub const UBLOCK: Fixture = Fixture {
    path: "data/ublock-matches.tsv",
    count: 221_451,
    header: Some("url\tsourceUrl\ttype\tblocked\tfilter"),
};
pub const LIVE: Fixture = Fixture {
    path: "data/regressions.tsv",
    count: 11,
    header: Some("url\tsourceUrl\ttype\tblocked"),
};

#[derive(Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserRequest {
    pub frame_url: String,
    pub url: String,
    pub cpt: String,
}

impl BrowserRequest {
    // An opaque origin cannot supply a source hostname.
    pub fn source(&self) -> &str {
        if self.frame_url.starts_with("about:") || self.frame_url.starts_with("blob:") {
            ""
        } else {
            &self.frame_url
        }
    }

    pub fn request(&self, id: usize) -> adblock::request::Request {
        adblock::request::Request::new(&self.url, self.source(), &self.cpt, "")
            .unwrap_or_else(|e| panic!("data/requests.json#{id} construction: {e}"))
    }
}

#[derive(Clone)]
pub struct Rows<T> {
    fixture: Fixture,
    digest: String,
    rows: Vec<(usize, T)>,
}

impl Fixture {
    pub fn load<T: DeserializeOwned>(self) -> Rows<T> {
        let text = std::fs::read_to_string(self.path)
            .unwrap_or_else(|e| panic!("{} discovery: {e}", self.path));
        let digest = include_str!("inputs.sha256")
            .lines()
            .filter_map(|s| s.split_once("  "))
            .find(|(_, path)| *path == self.path)
            .expect("missing fixture digest")
            .0;
        self.decode(&text, digest)
    }

    fn decode<T: DeserializeOwned>(self, text: &str, digest: &str) -> Rows<T> {
        let path = self.path;
        assert_eq!(
            format!("{:x}", Sha256::digest(text.as_bytes())),
            digest,
            "{path} digest"
        );
        let mut lines = text.lines();
        if let Some(header) = self.header {
            assert_eq!(lines.next(), Some(header), "{path} header");
        }
        let discovered = lines.clone().count();
        assert_eq!(
            discovered,
            self.count,
            "{path} discovery at #{}",
            discovered.min(self.count) + 1
        );
        let mut rows = Vec::with_capacity(discovered);
        if self.header.is_some() {
            let mut reader = csv::ReaderBuilder::new()
                .delimiter(b'\t')
                .from_reader(text.as_bytes());
            let headers = reader.headers().unwrap().clone();
            for record in reader.records() {
                let id = rows.len() + 1;
                let record = record.unwrap_or_else(|e| panic!("{path}#{id} decode: {e}"));
                let line = record.position().unwrap().line() as usize;
                assert_eq!(
                    line,
                    id + 1,
                    "{path}#{id} decode: skipped or multiline record"
                );
                let value = record
                    .deserialize(Some(&headers))
                    .unwrap_or_else(|e| panic!("{path}#{id} decode: {e}"));
                rows.push((id, value));
            }
        } else {
            for (index, line) in lines.enumerate() {
                let id = index + 1;
                let value = serde_json::from_str(line)
                    .unwrap_or_else(|e| panic!("{path}#{id} decode: {e}"));
                rows.push((id, value));
            }
        }
        let result = Rows {
            fixture: self,
            digest: digest.into(),
            rows,
        };
        result.reconcile("decode", self.count);
        result
    }
}

impl<T> Rows<T> {
    fn reconcile(&self, stage: &str, expected: usize) {
        let path = self.fixture.path;
        for (index, (id, _)) in self.rows.iter().enumerate() {
            assert_eq!(
                *id,
                index + 1,
                "{path} {stage}: expected #{}, got #{id}",
                index + 1
            );
        }
        assert_eq!(
            self.rows.len(),
            expected,
            "{path} {stage} at #{}",
            expected.min(self.rows.len()) + 1
        );
    }

    pub fn map<U>(self, mut prepare: impl FnMut(usize, T) -> U) -> Rows<U> {
        let rows = self
            .rows
            .into_iter()
            .map(|(id, v)| (id, prepare(id, v)))
            .collect();
        Rows {
            fixture: self.fixture,
            digest: self.digest,
            rows,
        }
    }

    pub fn run(&self, name: &'static str, mut execute: impl FnMut(usize, &T)) {
        self.visit(name, self.fixture.count, &mut execute);
    }

    // The two post-load memory measurements deliberately use exactly this prefix.
    pub fn memory_sample(&self, name: &'static str, mut execute: impl FnMut(usize, &T)) {
        assert_eq!(self.fixture.path, REQUESTS.path);
        self.visit(name, 1000, &mut execute);
    }

    fn visit(&self, name: &'static str, count: usize, execute: &mut impl FnMut(usize, &T)) {
        assert_eq!(
            self.rows.len(),
            self.fixture.count,
            "{} {name} execute at #{}",
            self.fixture.path,
            self.rows.len().min(self.fixture.count) + 1
        );
        let mut executed = 0;
        let path = self.fixture.path;
        for (id, row) in self.rows.iter().take(count) {
            assert_eq!(
                *id,
                executed + 1,
                "{path} {name} execute: expected #{}, got #{id}",
                executed + 1
            );
            execute(*id, row);
            executed += 1;
        }
        assert_eq!(
            executed,
            count,
            "{path} {name} execute at #{}",
            executed + 1
        );
        let total = self.fixture.count;
        let skipped = total - executed;
        // Only the first complete pass of each consumer counts toward coverage.
        static REPORTED: std::sync::Mutex<std::collections::BTreeSet<&'static str>> =
            std::sync::Mutex::new(std::collections::BTreeSet::new());
        if REPORTED.lock().unwrap().insert(name) {
            let reason = if skipped == 0 {
                "-"
            } else {
                "1001..242945:memory-prefix"
            };
            eprintln!(
                "ledger {name} {path} {} discovered={total} decoded={total} rejected=0 executed={executed} skipped={skipped} {reason}",
                self.digest
            );
        }
    }
}

/// Optional row-by-row evidence. Each line is independently comparable, including
/// exceptions, debug provenance, redirects, rewrites and important matches.
pub struct Decisions(Option<std::io::BufWriter<std::fs::File>>);
impl Decisions {
    pub fn new(name: &str) -> Self {
        Self(std::env::var_os("ADBLOCK_DECISIONS").map(|dir| {
            let path = std::path::PathBuf::from(dir).join(format!("{name}.jsonl"));
            std::io::BufWriter::new(std::fs::File::create(path).unwrap())
        }))
    }
    pub fn record(&mut self, id: usize, result: &adblock::blocker::BlockerResult) {
        if let Some(writer) = &mut self.0 {
            serde_json::to_writer(&mut *writer, &(id, result.should_block(), result)).unwrap();
            writeln!(writer).unwrap();
        }
    }
    pub fn finish(self) {
        if let Some(mut writer) = self.0 {
            writer.flush().unwrap();
        }
    }
}
