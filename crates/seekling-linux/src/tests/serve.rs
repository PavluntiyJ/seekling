//! The server, spoken to as the window does.

use super::TempDir;
use std::fs;
use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Write, pipe};
use std::path::PathBuf;
use std::thread::{self, JoinHandle};

/// A window. The tests would wait for ever for an answer that doesn't come, which the limit on the CI job ends.
struct Talk {
    to: Option<PipeWriter>,
    from: BufReader<PipeReader>,
    server: Option<JoinHandle<()>>,
}

impl Talk {
    fn new(cache: Option<String>) -> Talk {
        let (input, to) = pipe().unwrap();
        let (from, out) = pipe().unwrap();
        let cache = cache.map(PathBuf::from);
        let server = thread::spawn(move || crate::serve(cache.as_deref(), input, out).unwrap());
        Talk { to: Some(to), from: BufReader::new(from), server: Some(server) }
    }
    fn say(&mut self, line: &str) {
        writeln!(self.to.as_ref().unwrap(), "{line}").unwrap();
    }
    /// The next line that starts like this; others before it are passed over.
    fn hear(&mut self, start: &str) -> String {
        loop {
            let mut line = String::new();
            assert!(self.from.read_line(&mut line).unwrap() > 0, "the server ended before {start}");
            if line.starts_with(start) {
                return line.trim_end_matches('\n').to_owned();
            }
        }
    }
    /// The names a search finds, and how often each was opened. Asks again for as long as the index moves on.
    fn find(&mut self, id: u64, what: &str) -> Vec<String> {
        self.say(&format!("find\t{id}\t{what}"));
        let found = self.hear(&format!("found\t{id}\t"));
        let count = found.split('\t').nth(2).unwrap();
        self.say(&format!("rows\t{id}\t0\t100"));
        let mut out = Vec::new();
        loop {
            let mut line = String::new();
            assert!(self.from.read_line(&mut line).unwrap() > 0);
            let f: Vec<&str> = line.trim_end_matches('\n').split('\t').collect();
            match f[..] {
                ["row", _, _, _, _, _, opened, path] => out.push(format!("{}:{opened}", path.rsplit('/').next().unwrap())),
                ["end", _] => break,
                _ => {}
            }
        }
        assert_eq!(count, out.len().to_string(), "{what}");
        out
    }
    fn end(mut self) {
        self.to = None;
        self.server.take().unwrap().join().unwrap();
    }
}

fn tree() -> TempDir {
    let tmp = TempDir::new();
    tmp.dir("tree");
    tmp.put("tree/small.txt", "needle");
    tmp.put("tree/large.txt", "x".repeat(5000));
    tmp.put("tree/other.md", "needle");
    tmp
}

#[test]
fn searches_are_answered_sorted_and_filtered() {
    let tmp = tree();
    let mut t = Talk::new(None);
    t.say(&format!("roots\t{}\tnot/absolute", tmp.at("tree")));
    assert_eq!(t.hear("state\tscanning"), "state\tscanning\t0\t0\t0");
    assert!(t.hear("state\tready").ends_with("\t0\t0"));
    t.hear("changed");
    assert_eq!(t.find(1, "name\t0\t\text:txt"), ["large.txt:0", "small.txt:0"]);
    assert_eq!(t.find(2, "size\t0\t\text:txt"), ["small.txt:0", "large.txt:0"]);
    assert_eq!(t.find(3, "name\t1\text:txt\t"), ["small.txt:0", "large.txt:0"]);
    assert_eq!(t.find(4, "name\t0\t\tcontent:needle"), ["other.md:0", "small.txt:0"]);
    t.say("find\t5\tname\t0\t\tregex:(");
    assert!(t.hear("bad\t5\t").len() > 6);
    t.say("own\ttexts\text:txt");
    assert_eq!(t.find(6, "name\t0\t\ttexts: size:>1k"), ["large.txt:0"]);
    // The rows of an older search are gone.
    t.say("rows\t4\t0\t10");
    assert_eq!(t.hear(""), "end\t4");
    // Nonsense is passed over.
    for line in ["", "\t\t", "what", "find\tx", "rows\t6"] {
        t.say(line);
    }
    t.say("rows\t6\t1\t18446744073709551615");
    assert_eq!(t.hear(""), "end\t6");
    t.end();
}

#[test]
fn changes_are_followed_and_opened_files_counted() {
    let tmp = tree();
    let cache = tmp.at("index.sfidx");
    let mut t = Talk::new(Some(cache.clone()));
    t.say(&format!("roots\t{}", tmp.at("tree")));
    t.hear("state\tready");
    t.hear("changed");
    tmp.put("tree/new.txt", "");
    t.hear("changed");
    assert_eq!(t.find(1, "name\t0\t\tnew"), ["new.txt:0"]);
    t.say(&format!("opened\t{0}\t{0}\t{1}", tmp.at("tree/new.txt"), tmp.at("tree/small.txt")));
    t.hear("changed");
    assert_eq!(t.find(2, "runs\t1\t\text:txt"), ["new.txt:2", "small.txt:1", "large.txt:0"]);
    assert_eq!(t.find(3, "name\t0\t\truncount:>1"), ["new.txt:2"]);
    t.say(&format!("moved\t{}\t{}", tmp.at("tree/new.txt"), tmp.at("tree/large.txt")));
    t.hear("changed");
    assert_eq!(t.find(4, "name\t0\t\truncount:>1"), ["large.txt:2"]);
    t.end();
    assert!(fs::read_to_string(tmp.at("runs.txt")).unwrap().contains("large.txt"));
    // The next start has the saved index and the counts before any scan.
    let mut t = Talk::new(Some(cache));
    assert_eq!(t.find(1, "name\t0\t\truncount:>0"), ["large.txt:2", "small.txt:1"]);
    t.say("forget");
    t.hear("changed");
    t.end();
    assert_eq!(fs::read_to_string(tmp.at("runs.txt")).unwrap(), "");
}
