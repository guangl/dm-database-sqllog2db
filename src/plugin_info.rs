//! Metadata read by single-file dameng-cli hosts before installation.

const BASH_COMPLETION: &str = r#"_sqllog2db_complete() {
    local candidate
    COMPREPLY=()
    while IFS= read -r candidate; do
        COMPREPLY+=("$candidate")
    done < <(sqllog2db __complete "${COMP_WORDS[@]:1:COMP_CWORD}")
}
complete -o filenames -F _sqllog2db_complete sqllog2db"#;

const ZSH_COMPLETION: &str = r#"_sqllog2db_complete() {
    local -a candidates
    candidates=("${(@f)$(sqllog2db __complete "${(@)words[2,CURRENT-1]}" "$PREFIX")}")
    [[ -n $candidates[1] ]] && compadd -- "${candidates[@]}"
}
compdef _sqllog2db_complete sqllog2db"#;

/// Write the host's v1 TOML document to stdout.
pub(super) fn print() {
    let metadata = toml::toml! {
        api_version = 1
        id = "@guangl/sqllog2db"
        name = "达梦 SQL 日志导出"
        version = (env!("CARGO_PKG_VERSION"))
        description = (env!("CARGO_PKG_DESCRIPTION"))
        [completions]
        bash = (BASH_COMPLETION)
        zsh = (ZSH_COMPLETION)
    };
    print!("{metadata}");
}
