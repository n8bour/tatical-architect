mod common;
use common::FakePlugin;

#[test]
fn raw_with_args_prints_each_reply() {
    let p = FakePlugin::start(|c| if c == "EVENTS" { "OK a\u{1e}b".into() } else { "ERR x".into() });
    let r = p.fmb(&["raw", "PING", "VERSION", "EVENTS"]);
    assert!(r.ok, "{r:?}");
    assert!(r.stdout.contains("> PING\nPONG ready\n"), "{}", r.stdout);
    assert!(r.stdout.contains("> VERSION\nOK 0.4.2 27.1.0.2505117\n"), "{}", r.stdout);
    assert!(r.stdout.contains("> EVENTS\nOK a\nb\n"), "record separator shown as newline: {}", r.stdout);
    assert_eq!(p.received(), ["PING", "VERSION", "EVENTS"]);
}

#[test]
fn raw_reads_lines_from_stdin_until_eof() {
    let p = FakePlugin::basic();
    let r = p.fmb_stdin(&["raw"], "PING\n\n  VERSION  \nREFS");
    assert!(r.ok, "{r:?}");
    assert_eq!(p.received(), ["PING", "VERSION", "REFS"]);
    assert!(r.stdout.contains("> REFS\nOK session=1"), "{}", r.stdout);
}

#[test]
fn raw_refuses_write_verbs_without_yes() {
    let p = FakePlugin::basic();
    let r = p.fmb(&["raw", "PING", "SENDJ 1 FM.UI.X - null"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("--yes"), "{}", r.stderr);
    assert!(p.received().is_empty(), "nothing may be sent when a later arg is refused: {:?}", p.received());
    let r = p.fmb_stdin(&["raw"], "PING\nWRITE FM.UI.X|a|1 1\n");
    assert!(!r.ok && r.stderr.contains("--yes"), "{r:?}");
    assert_eq!(p.received(), ["PING"]);
}

#[test]
fn raw_sends_write_verbs_with_yes() {
    let p = FakePlugin::start(|_| "OK".into());
    let r = p.fmb(&["--yes", "raw", "SETDATA 7600:4 [\"SI.Core.DynamicNumber\",\"1\"]"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(p.received_verb("SETDATA").len(), 1);
}

#[test]
fn status_reports_plugin_and_fm_version() {
    let p = FakePlugin::basic();
    let r = p.fmb(&["status"]);
    assert!(r.ok, "{r:?}");
    assert!(r.stdout.contains("ready"), "{}", r.stdout);
    assert!(r.stdout.contains("0.4.2") && r.stdout.contains("27.1.0.2505117"), "{}", r.stdout);
}

#[test]
fn status_fails_when_nothing_listens() {
    // port 0 can never be connected to
    let r = common::run_fmb(1, &["status"], "");
    assert!(!r.ok);
    assert!(r.stderr.contains("not reachable"), "{}", r.stderr);
}

#[test]
fn context_prints_manager_and_team() {
    let p = FakePlugin::basic();
    let r = p.fmb(&["context"]);
    assert!(r.ok, "{r:?}");
    assert!(r.stdout.contains("17439426") && r.stdout.contains("402653436"), "{}", r.stdout);
}
