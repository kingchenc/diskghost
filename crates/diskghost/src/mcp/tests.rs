//! The protocol, and what no tool may do. Every tool over real files, by the program
//! itself, is in `tests/mcp.rs`.

use super::*;
use std::time::Instant;

/// What the server says, line by line.
#[derive(Clone, Default)]
struct Said(Arc<Mutex<Vec<u8>>>);

impl Write for Said {
    fn write(&mut self, part: &[u8]) -> std::io::Result<usize> {
        lock(&self.0).extend_from_slice(part);
        Ok(part.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Said {
    fn all(&self) -> Vec<Value> {
        let said = lock(&self.0).clone();
        let lines = std::str::from_utf8(&said).unwrap().lines();
        lines.map(|l| serde_json::from_str(l).unwrap()).collect()
    }
}

fn server() -> (Arc<Server>, Said) {
    let said = Said::default();
    let tools = tools::Tools::new();
    (Server::new(Box::new(said.clone()), tools), said)
}

/// All that comes back for these lines, once every call is answered.
fn told(lines: &[&str]) -> Vec<Value> {
    let (server, said) = server();
    server.listen(lines.join("\n").as_bytes());
    until(|| lock(&server.calls).is_empty());
    // The answer is written right after the call is taken off.
    let want = said.all().len();
    until(|| Arc::strong_count(&server) == 1);
    assert!(said.all().len() >= want);
    let mut all = said.all();
    // A call is answered by its own thread: who comes first is open.
    all.sort_by_key(|m| m["result"].get("content").is_some());
    all
}

fn until(so: impl Fn() -> bool) {
    let began = Instant::now();
    while !so() {
        assert!(began.elapsed() < Duration::from_secs(60), "it never came");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn code(of: &Value) -> i64 {
    assert!(of.get("result").is_none());
    of["error"]["code"].as_i64().unwrap()
}

/// A request by the newest version.
fn each(id: u32, method: &str, mut params: Value) -> String {
    params["_meta"] = json!({VERSION_KEY: NEWEST, CAPABILITIES_KEY: {}});
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

const BEGIN: &str = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#;
const BEGUN: &str = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;

#[test]
fn the_older_versions_begin_and_go_on() {
    for (asks, gets) in [
        ("2025-06-18", "2025-06-18"),
        ("2025-11-25", "2025-11-25"),
        ("2024-11-05", "2025-11-25"),
        ("2026-07-28", "2025-11-25"),
    ] {
        let begin = BEGIN.replace("2025-06-18", asks);
        let list = r#"{"jsonrpc":"2.0","id":"a","method":"tools/list"}"#;
        let ping = r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#;
        let call =
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_jobs"}}"#;
        let said = told(&[&begin, BEGUN, list, ping, call]);
        assert_eq!(said.len(), 4, "{said:?}");
        let begun = &said[0]["result"];
        assert_eq!(begun["protocolVersion"], gets);
        assert_eq!(begun["serverInfo"]["name"], "diskghost");
        assert_eq!(begun["capabilities"], json!({"tools": {}}));
        assert_eq!(said[1]["id"], "a");
        // Nothing of the newer version is in it.
        assert_eq!(said[1]["result"].as_object().unwrap().len(), 1);
        assert_eq!(said[2]["result"], json!({}));
        let answer = &said[3]["result"];
        assert_eq!(answer["isError"], false);
        assert_eq!(answer["content"][0]["text"], r#"{"jobs":[]}"#);
        assert!(answer.get("resultType").is_none());
    }
}

#[test]
fn the_newest_version_is_said_by_each_request() {
    let said = told(&[
        &each(1, "server/discover", json!({})),
        &each(2, "tools/list", json!({})),
        &each(3, "initialize", json!({})),
        &each(
            4,
            "tools/call",
            json!({"name": "list_jobs", "arguments": {}}),
        ),
    ]);
    assert_eq!(code(&said[2]), METHOD_NOT_FOUND);
    for (nth, answer) in [&said[0], &said[1], &said[3]].into_iter().enumerate() {
        let r = &answer["result"];
        assert_eq!(r["resultType"], "complete", "{nth}");
        assert_eq!(r["_meta"][SERVER_KEY]["name"], "diskghost");
        assert_eq!(r.get("ttlMs").is_some(), nth < 2);
        assert_eq!(r.get("cacheScope").is_some(), nth < 2);
    }
    assert_eq!(said[0]["result"]["supportedVersions"], json!([NEWEST]));
    assert!(said[0]["result"]["instructions"].is_string());

    // Another version, none, and none of what has to be said beside it.
    let other = each(5, "tools/list", json!({})).replace(NEWEST, "1900-01-01");
    let none = r#"{"jsonrpc":"2.0","id":6,"method":"server/discover"}"#;
    let half = each(7, "tools/list", json!({})).replace(CAPABILITIES_KEY, "other");
    let said = told(&[&other, none, &half]);
    assert_eq!(code(&said[0]), UNSUPPORTED_VERSION);
    let data = json!({"supported": [NEWEST], "requested": "1900-01-01"});
    assert_eq!(said[0]["error"]["data"], data);
    assert_eq!(
        (code(&said[1]), code(&said[2])),
        (INVALID_PARAMS, INVALID_PARAMS)
    );
}

#[test]
fn what_is_no_request_is_said_and_ends_nothing() {
    let long = format!(
        r#"{{"jsonrpc":"2.0","id":9,"method":"{}"}}"#,
        "x".repeat(5 << 20)
    );
    let call = |params: &str| {
        format!(r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{params}}}"#)
    };
    let cases = [
        ("{", PARSE_ERROR),
        ("\u{0}", PARSE_ERROR),
        ("[]", INVALID_REQUEST),
        (
            r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#,
            INVALID_REQUEST,
        ),
        ("7", INVALID_REQUEST),
        (r#"{"jsonrpc":"2.0","id":1}"#, INVALID_REQUEST),
        (
            r#"{"jsonrpc":"2.0","id":null,"method":"tools/list"}"#,
            INVALID_REQUEST,
        ),
        (
            r#"{"jsonrpc":"2.0","id":{},"method":"tools/list"}"#,
            INVALID_REQUEST,
        ),
        (
            r#"{"jsonrpc":"2.0","id":1.5,"method":"tools/list"}"#,
            INVALID_REQUEST,
        ),
        (r#"{"id":1,"method":"tools/list"}"#, INVALID_REQUEST),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":[]}"#,
            INVALID_PARAMS,
        ),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"cursor":"x"}}"#,
            INVALID_PARAMS,
        ),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"resources/list"}"#,
            METHOD_NOT_FOUND,
        ),
        (&long, INVALID_REQUEST),
        (&call("{}"), INVALID_PARAMS),
        (&call(r#"{"name":"rm"}"#), INVALID_PARAMS),
        (
            &call(r#"{"name":"list_jobs","arguments":[]}"#),
            INVALID_PARAMS,
        ),
    ];
    for (line, want) in cases {
        // The next one is answered as ever.
        let said = told(&[BEGIN, line, r#"{"jsonrpc":"2.0","id":8,"method":"ping"}"#]);
        let short = &line[..line.len().min(80)];
        assert_eq!(said.len(), 3, "{short}: {said:?}");
        assert_eq!(code(&said[1]), want, "{short}");
        assert_eq!(
            (&said[2]["id"], &said[2]["result"]),
            (&json!(8), &json!({}))
        );
    }
    // Told something, or answered: nothing comes back.
    let quiet = [
        BEGUN,
        "",
        "  ",
        r#"{"jsonrpc":"2.0","method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled"}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":77}}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
    ];
    assert_eq!(told(&quiet).len(), 0);
}

#[test]
fn a_wrong_question_is_said_in_words() {
    let relative = json!({"path": "some/folder"});
    let nowhere = std::env::temp_dir().join("diskghost no such folder");
    let nowhere = json!({"path": nowhere.to_str().unwrap()});
    let here = std::env::temp_dir();
    let here = here.to_str().unwrap();
    let mut cases = vec![
        ("scan_folder", json!({}), "needs path"),
        ("scan_folder", json!({"path": 7}), "is a text"),
        ("scan_folder", json!({"path": ""}), "is empty"),
        ("scan_folder", json!({"path": "a\u{0}b"}), "zero in it"),
        ("scan_folder", relative, "no whole path"),
        ("scan_folder", nowhere, "there is no folder"),
        (
            "scan_folder",
            json!({"path": here, "limit": 0}),
            "from 1 to 200",
        ),
        (
            "scan_folder",
            json!({"path": here, "limit": -1}),
            "from 1 to 200",
        ),
        (
            "scan_folder",
            json!({"path": here, "delete": true}),
            "takes no \"delete\", only: ",
        ),
        (
            "scan_folder",
            json!({"path": here, "exclude": "x"}),
            "list of at most 100",
        ),
        (
            "scan_folder",
            json!({"path": here, "exclude": ["[x"]}),
            "no such pattern",
        ),
        (
            "look_into_folder",
            json!({"job": "job-9"}),
            "no job of that name",
        ),
        ("find_files", json!({"pattern": "x"}), "exactly one of"),
        (
            "find_files",
            json!({"pattern": "x", "path": here, "everywhere": true}),
            "exactly one of",
        ),
        (
            "find_files",
            json!({"pattern": "[x", "path": here}),
            "invalid glob",
        ),
        (
            "find_files",
            json!({"pattern": "x", "path": here, "only": "links"}),
            "is one of",
        ),
        ("find_duplicates", json!({}), "either path or everywhere"),
        (
            "find_duplicates",
            json!({"everywhere": "yes"}),
            "true or false",
        ),
        ("propose_cleanup", json!({"paths": []}), "at least one"),
        ("propose_cleanup", json!({"paths": ["x"]}), "no whole path"),
        ("job_result", json!({"job": "../x"}), "no job of that name"),
        ("cancel_job", json!({"job": "job-1"}), "no job of that name"),
    ];
    // Windows would show that machine who the user is.
    if cfg!(windows) {
        for far in [
            r"\\server\share",
            "//server/share",
            r"\\?\UNC\server\share",
            r"\\.\pipe\x",
        ] {
            cases.push(("scan_folder", json!({"path": far}), "on another machine"));
            cases.push((
                "propose_cleanup",
                json!({"paths": [here], "keep_in": [far]}),
                "on another machine",
            ));
        }
    }
    for (tool, arguments, want) in cases {
        let call = each(
            1,
            "tools/call",
            json!({"name": tool, "arguments": arguments}),
        );
        let said = told(&[&call]);
        let answer = &said[0]["result"];
        let words = answer["content"][0]["text"].as_str().unwrap();
        assert_eq!(answer["isError"], true, "{tool} {arguments}: {words}");
        assert!(words.contains(want), "{tool} {arguments}: {words}");
    }
}

/// A job that ends when it is told to.
fn endless(server: &Server) -> Arc<jobs::Job<tools::Outcome>> {
    server.tools.start_for_test(|p| {
        while !p.cancelled() {
            std::thread::sleep(Duration::from_millis(1));
        }
        Err("it was told to end".into())
    })
}

#[test]
fn a_call_can_be_cancelled_and_says_how_far_it_is() {
    let (server, said) = server();
    let job = endless(&server);
    let mut ask = json!({"name": "job_result", "arguments": {"job": job.id, "wait_seconds": 50}});
    ask["_meta"] = json!({VERSION_KEY: NEWEST, CAPABILITIES_KEY: {}, "progressToken": "how far"});
    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ask});
    server.listen(format!("{ask}\n{ask}\n").as_bytes());
    // The same id again, while the first is under way.
    assert_eq!(code(&said.all()[0]), INVALID_REQUEST);
    until(|| said.all().len() >= 3);
    for (nth, told) in said.all()[1..3].iter().enumerate() {
        assert_eq!(told["method"], "notifications/progress");
        assert_eq!(told["params"]["progressToken"], "how far");
        assert_eq!(told["params"]["progress"], nth + 1);
        assert!(told["params"]["message"].is_string());
    }
    let other =
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"1"}}"#;
    let cancel = other.replace("\"1\"", "1");
    server.listen(other.as_bytes());
    assert_eq!(lock(&server.calls).len(), 1);
    server.listen(cancel.as_bytes());
    until(|| Arc::strong_count(&server) == 1);
    // No answer any more; and who only waited has not stopped the job.
    assert!(said.all().iter().all(|m| m.get("result").is_none()));
    assert!(job.result().is_none());
    server.tools.stop(Duration::from_secs(60));
    assert!(job.result().unwrap().err().unwrap().contains("was stopped"));
}

#[test]
fn jobs_are_bounded_and_kept_a_while() {
    let (server, _) = server();
    let running: Vec<_> = (0..4).map(|_| endless(&server)).collect();
    let jobs = server.tools.jobs_for_test();
    let more = jobs.start("one more".into(), |_| Err("never".into()));
    assert!(more.err().unwrap().contains("4 jobs run already"));
    // One that breaks is a failure of its own.
    running[0].progress.cancel();
    running[0].wait(Duration::from_secs(60));
    let broken = jobs
        .start("broken".into(), |_| panic!("on purpose"))
        .unwrap();
    broken.wait(Duration::from_secs(60));
    assert!(broken.result().unwrap().err().unwrap().contains("a fault"));
    // Those that run stay, and of those that ended the last four.
    for nth in 0..6 {
        let job = jobs
            .start(format!("quick {nth}"), |_| Err("done".into()))
            .unwrap();
        job.wait(Duration::from_secs(60));
    }
    let left: Vec<_> = jobs.list().iter().map(|j| j.what.clone()).collect();
    let running = left.iter().filter(|w| *w == "for a test").count();
    assert_eq!(running, 3, "{left:?}");
    let quick: Vec<_> = left.iter().filter(|w| *w != "for a test").collect();
    assert_eq!(quick, ["quick 2", "quick 3", "quick 4", "quick 5"]);
    // Four more that end at once, with nobody who starts another one after them.
    server.tools.stop(Duration::from_secs(60));
    assert_eq!(jobs.list().len(), 4);
    let last: Vec<_> = (0..4).map(|_| endless(&server)).collect();
    assert_eq!(jobs.list().len(), 8);
    last.iter().for_each(|j| j.progress.cancel());
    last.iter().for_each(|j| j.wait(Duration::from_secs(60)));
    let left = jobs.list();
    assert_eq!(left.len(), 4);
    assert!(left.iter().all(|j| last.iter().any(|l| l.id == j.id)));
}

/// An assistant can look, search and propose; it cannot delete or carry out anything.
/// Whoever adds a tool has to come by here.
#[test]
fn these_are_the_tools() {
    let all = tools::definitions();
    let names: Vec<_> = all.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "list_drives",
            "scan_folder",
            "look_into_folder",
            "find_files",
            "find_duplicates",
            "propose_cleanup",
            "job_result",
            "list_jobs",
            "cancel_job"
        ]
    );
    for t in all {
        let takes = &t["inputSchema"];
        assert_eq!(takes["type"], "object");
        assert_eq!(takes["additionalProperties"], false);
        for needed in takes["required"].as_array().unwrap() {
            assert!(takes["properties"].get(needed.as_str().unwrap()).is_some());
        }
        assert_eq!(t["annotations"]["destructiveHint"], false);
        let writes = t["name"] == "propose_cleanup";
        assert_eq!(t["annotations"]["readOnlyHint"], !writes);
    }
}

/// The server's part of the program names nothing that deletes, moves, writes or runs
/// something: neither of the core, nor of the system.
#[test]
fn nothing_here_can_change_a_file() {
    let parts = [
        include_str!("mod.rs"),
        include_str!("jobs.rs"),
        include_str!("tools.rs"),
    ];
    // Only what is on this list is taken from the core.
    let from_core = [
        "data_dir",
        "find_duplicates_with_progress",
        "find_everywhere",
        "format_timestamp",
        "human_size",
        "mounted_drives",
        "phase",
        "remembered_drives",
        "shown_is_ambiguous",
        "validate_globs",
        "write_plan",
        "Alikes",
        "DirSize",
        "DriveState",
        "DupGroup",
        "FileEntry",
        "FindReport",
        "HashCache",
        "IgnoreList",
        "Keep",
        "Kind",
        "LeftOut",
        "NotEntered",
        "Options",
        "Plan",
        "PlanFile",
        "PlanGroup",
        "PlanOptions",
        "PlanSummary",
        "Progress",
        "Query",
        "ScanTree",
    ];
    // And this from the rest of the command line.
    let from_here = ["drives::{equal_everywhere, Equal}"];
    let mut seen = 0;
    for part in parts {
        for (at, _) in part.match_indices("diskghost_core::") {
            let rest = &part[at + "diskghost_core::".len()..];
            let word = |c: char| c.is_alphanumeric() || c == '_';
            let names = match rest.strip_prefix('{') {
                Some(list) => &list[..list.find('}').unwrap()],
                None => &rest[..rest.find(|c| !word(c)).unwrap()],
            };
            for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                assert!(from_core.contains(&name), "{name} of the core is new here");
                seen += 1;
            }
        }
        for (at, _) in part.match_indices("crate::") {
            let rest = &part[at + "crate::".len()..];
            assert!(
                from_here.iter().any(|h| rest.starts_with(h)),
                "{}",
                &rest[..40]
            );
        }
        // Of the files of the system: a folder is made for the proposals.
        for (at, _) in part.match_indices("fs::") {
            assert!(
                part[at..].starts_with("fs::create_dir_all(&dir)"),
                "{}",
                &part[at..at + 40]
            );
        }
        for word in [
            "File::",
            "OpenOptions",
            "Command",
            "extern",
            "unsafe",
            "remove_",
            "rename",
        ] {
            // What is taken out of a list in memory is no file.
            let left = part.replace(".remove(", "");
            assert!(!left.contains(word), "{word}");
        }
    }
    assert!(seen > 25, "{seen}");
    // The file is made by the core, where none is, in one folder and by a name of ours.
    let tools = parts[2];
    assert_eq!(tools.matches("write_plan(").count(), 1);
    assert!(tools.contains(r#"data.join("proposals")"#));
    assert!(tools.contains("write_plan(roots, &dir.join(name), opts, p, None)"));
}
