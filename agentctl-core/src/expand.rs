use crate::model::{Skill, Workspace};

pub fn expand_env(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '$' && i + 1 < chars.len() {
            if chars[i + 1] == '{' {
                if let Some(close) = chars[i + 2..].iter().position(|&ch| ch == '}') {
                    let name: String = chars[i + 2..i + 2 + close].iter().collect();
                    match std::env::var(&name) {
                        Ok(v) => out.push_str(&v),
                        Err(_) => {
                            out.push('$');
                            out.push('{');
                            out.push_str(&name);
                            out.push('}');
                        }
                    }
                    i += close + 3;
                    continue;
                }
            } else if chars[i + 1].is_ascii_alphanumeric() || chars[i + 1] == '_' {
                let mut j = i + 1;
                while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_') {
                    j += 1;
                }
                let name: String = chars[i + 1..j].iter().collect();
                match std::env::var(&name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => {
                        out.push('$');
                        out.push_str(&name);
                    }
                }
                i = j;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

pub fn expand_workspace(ws: &Workspace) -> Workspace {
    let mut ws = ws.clone();
    for skill in ws.skills.values_mut() {
        if let Skill::Mcp {
            command,
            args,
            env,
            url,
        } = skill
        {
            if let Some(cmd) = command {
                *cmd = expand_env(cmd);
            }
            for arg in args {
                *arg = expand_env(arg);
            }
            for val in env.values_mut() {
                *val = expand_env(val);
            }
            if let Some(u) = url {
                *u = expand_env(u);
            }
        }
    }
    for harness in &mut ws.harnesses {
        if let Some(extra) = &mut harness.extra {
            *extra = expand_toml_value(extra);
        }
    }
    ws
}

fn expand_toml_value(value: &toml::Value) -> toml::Value {
    match value {
        toml::Value::String(s) => toml::Value::String(expand_env(s)),
        toml::Value::Array(items) => {
            toml::Value::Array(items.iter().map(expand_toml_value).collect())
        }
        toml::Value::Table(map) => toml::Value::Table(
            map.iter()
                .map(|(k, v)| (k.clone(), expand_toml_value(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Lists `${NAME}` references in harness `extra` and MCP definitions whose variable is
/// unset in the environment, so `expand_workspace` would leave them literal. Only the braced
/// form is reported: a bare `$name` is usually shell syntax inside a hook command.
pub fn unresolved_env_vars(original: &Workspace) -> Vec<String> {
    fn scan(s: &str, out: &mut Vec<String>) {
        let mut rest = s;
        while let Some(start) = rest.find("${") {
            let after = &rest[start + 2..];
            let Some(close) = after.find('}') else { break };
            let name = &after[..close];
            if !name.is_empty() && !out.iter().any(|n| n == name) {
                out.push(name.to_string());
            }
            rest = &after[close + 1..];
        }
    }
    fn walk(v: &toml::Value, out: &mut Vec<String>) {
        match v {
            toml::Value::String(s) => scan(s, out),
            toml::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            toml::Value::Table(t) => t.values().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for skill in original.skills.values() {
        if let Skill::Mcp {
            command,
            args,
            env,
            url,
        } = skill
        {
            command.iter().for_each(|c| scan(c, &mut out));
            args.iter().for_each(|a| scan(a, &mut out));
            env.values().for_each(|e| scan(e, &mut out));
            url.iter().for_each(|u| scan(u, &mut out));
        }
    }
    for h in &original.harnesses {
        if let Some(extra) = &h.extra {
            walk(extra, &mut out);
        }
    }
    out.retain(|n| std::env::var(n).is_err());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_only_unset_braced_vars_in_extra() {
        let ws = crate::parse::parse_workspace_from_str(
            r#"
[global]
model = "m"

[[harnesses]]
provider = "claude"
config_path = "~/.claude"
extra = { env = { A = "${AGENTCTL_TEST_UNSET_X}", B = "${HOME}", C = "$r/x" } }
"#,
        )
        .unwrap();
        assert_eq!(unresolved_env_vars(&ws), vec!["AGENTCTL_TEST_UNSET_X".to_string()]);
    }

    #[test]
    fn expands_braced_env() {
        std::env::set_var("AGENTCTL_TEST_VAR", "hello");
        assert_eq!(expand_env("x ${AGENTCTL_TEST_VAR} y"), "x hello y");
    }

    #[test]
    fn expands_bare_env() {
        std::env::set_var("AGENTCTL_TEST_VAR", "hello");
        assert_eq!(expand_env("$AGENTCTL_TEST_VAR"), "hello");
    }

    #[test]
    fn leaves_unset_vars_untouched() {
        std::env::remove_var("AGENTCTL_TEST_UNSET");
        assert_eq!(expand_env("a $AGENTCTL_TEST_UNSET b"), "a $AGENTCTL_TEST_UNSET b");
        assert_eq!(expand_env("a ${AGENTCTL_TEST_UNSET} b"), "a ${AGENTCTL_TEST_UNSET} b");
    }

    #[test]
    fn leaves_non_env_dollar_untouched() {
        assert_eq!(expand_env("cost $5"), "cost $5");
    }
}