use super::*;

#[test]
fn fixed_positionals_advance_and_unknown_flags_do_not_consume_a_value() {
    let command = Command::new("test")
        .arg(Arg::new("first").index(1))
        .arg(Arg::new("second").index(2).value_parser(["fast", "slow"]));
    let result = candidates(command, &["--unknown".into(), "source".into(), "f".into()]);
    assert_eq!(result, ["fast"]);
    let repeated = Command::new("test").arg(
        Arg::new("items")
            .index(1)
            .action(clap::ArgAction::Append)
            .value_parser(["first", "second"]),
    );
    assert_eq!(
        candidates(repeated, &["first".into(), "s".into()]),
        ["second"]
    );
}

#[test]
fn excess_positionals_and_unknown_switches_are_ignored() {
    assert_eq!(
        candidates(
            Command::new("test"),
            &["extra".into(), "--typo".into(), "x".into()]
        ),
        [] as [String; 0]
    );
}

#[test]
fn completion_respects_subcommands_option_values_and_end_of_flags() {
    use clap::CommandFactory;
    for (args, expected) in [
        ("ru", Some("run")),
        ("--verbose run --in", Some("--input")),
        ("run -i input --out", Some("--output")),
        ("run --input=file --out", Some("--output")),
        ("stats --rank-by=p", Some("--rank-by=p95")),
        ("stats --rank-by p", Some("p95")),
        ("run -- input --out", None),
    ] {
        let words: Vec<_> = args.split_whitespace().map(String::from).collect();
        let result = candidates(crate::cli::opts::Cli::command(), &words);
        if let Some(value) = expected {
            assert!(result.iter().any(|v| v == value), "{args}: {result:?}");
        } else {
            assert_eq!(result, [] as [String; 0], "{args}: {result:?}");
        }
    }
}
