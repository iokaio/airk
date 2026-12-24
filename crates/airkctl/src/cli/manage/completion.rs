// SPDX-License-Identifier: Apache-2.0
//! `airk completion`: a script that completes commands, options and fixed
//! option values. It is generated from the parser, so it always matches this
//! `airk`, and it runs no AIRK command while completing.
use super::{super::Context, Answer, JsonOutput, Outcome, finish};
use clap::CommandFactory;
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(in crate::cli) enum Shell {
    Powershell,
    Bash,
    Zsh,
    Fish,
}

#[derive(clap::Args)]
pub(in crate::cli) struct CompletionCommand {
    #[arg(value_enum)]
    shell: Shell,
    #[command(flatten)]
    output: JsonOutput,
}

pub(in crate::cli) fn run(cx: &mut Context, command: &CompletionCommand) -> u8 {
    let outcome = answer(command.shell);
    finish(cx, "completion", command.output, outcome)
}

fn answer(shell: Shell) -> Outcome {
    let mut root = super::super::Cli::command();
    root.build();
    let words = Words::of(&root);
    let (name, script) = match shell {
        Shell::Powershell => ("powershell", powershell(&words)),
        Shell::Bash => ("bash", bash(&words)),
        Shell::Zsh => ("zsh", zsh(&words)),
        Shell::Fish => ("fish", fish(&words)),
    };
    Answer::new(json!({"shell": name, "script": script}), script)
}

/// What can follow at each place of a command line.
#[derive(Default)]
struct Words {
    /// Command path (`""` is the program) to its subcommands and options.
    commands: BTreeMap<String, Vec<String>>,
    /// `<path> <option>` to the option's fixed values.
    values: BTreeMap<String, Vec<String>>,
}

impl Words {
    fn of(root: &clap::Command) -> Self {
        let mut words = Self::default();
        words.visit(root, String::new());
        words
    }

    fn visit(&mut self, command: &clap::Command, path: String) {
        let mut next = Vec::new();
        for child in command
            .get_subcommands()
            .filter(|child| !child.is_hide_set())
        {
            next.push(child.get_name().to_owned());
            self.visit(child, format!("{path} {}", child.get_name()));
        }
        for argument in command.get_arguments().filter(|arg| !arg.is_hide_set()) {
            let values: Vec<_> = argument
                .get_possible_values()
                .iter()
                .filter(|value| !value.is_hide_set())
                .map(|value| value.get_name().to_owned())
                .collect();
            let takes_value = argument
                .get_num_args()
                .is_some_and(|count| count.takes_values());
            match argument.get_long() {
                Some(long) => {
                    if takes_value && !values.is_empty() {
                        self.values.insert(format!("{path} --{long}"), values);
                    }
                    next.push(format!("--{long}"));
                }
                // A positional argument with fixed values, such as a shell name.
                None if argument.is_positional() => next.extend(values),
                None => {}
            }
        }
        self.commands.insert(path, next);
    }

    /// The paths that a further word can extend to.
    fn paths(&self) -> impl Iterator<Item = &str> {
        self.commands
            .keys()
            .map(String::as_str)
            .filter(|path| !path.is_empty())
    }
}

/// Every word is a command, option or value name of the parser, so none
/// needs quoting inside single or double quotes.
fn joined(words: &[String]) -> String {
    words.join(" ")
}

fn bash_cases(words: &Words) -> (String, String) {
    let paths = words
        .paths()
        .map(|path| format!("\"{path}\""))
        .collect::<Vec<_>>()
        .join("|");
    let mut cases = String::new();
    for (at, next) in words.values.iter().chain(&words.commands) {
        cases.push_str(&format!("    \"{at}\") next=\"{}\" ;;\n", joined(next)));
    }
    (paths, cases)
}

/// `words` and `current` in the shell's own names; the rest is shared by
/// bash and zsh.
fn posix_body(words: &Words, list: &str, first: usize, current: &str) -> String {
    let (paths, cases) = bash_cases(words);
    let previous = format!("${{{list}[$(({current} - 1))]}}");
    format!(
        "  local at=\"\" next=\"\" i\n  for ((i = {first}; i < {current}; i++)); do\n    case \"$at ${{{list}[i]}}\" in\n      {paths}) at=\"$at ${{{list}[i]}}\" ;;\n    esac\n  done\n  local place=\"$at\"\n  case \"$at {previous}\" in\n{}  esac\n  case \"$place\" in\n{cases}  esac\n",
        words
            .values
            .keys()
            .map(|at| format!("    \"{at}\") place=\"{at}\" ;;\n"))
            .collect::<String>(),
    )
}

fn bash(words: &Words) -> String {
    format!(
        "# airk completion for bash. Load it with: source <(airk completion bash)\n_airk() {{\n{}  COMPREPLY=($(compgen -W \"$next\" -- \"${{COMP_WORDS[COMP_CWORD]}}\"))\n}}\ncomplete -o default -F _airk airk\n",
        posix_body(words, "COMP_WORDS", 1, "COMP_CWORD")
    )
}

fn zsh(words: &Words) -> String {
    format!(
        "#compdef airk\n# airk completion for zsh. Load it with: source <(airk completion zsh)\n_airk() {{\n{}  if [[ -n \"$next\" ]]; then\n    compadd -- ${{=next}}\n  else\n    _files\n  fi\n}}\ncompdef _airk airk\n",
        posix_body(words, "words", 2, "CURRENT")
    )
}

fn fish(words: &Words) -> String {
    let paths = words
        .paths()
        .map(|path| format!("'{path}'"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut cases = String::new();
    for (at, next) in words.values.iter().chain(&words.commands) {
        cases.push_str(&format!(
            "    case '{at}'\n      string split ' ' -- '{}'\n",
            joined(next)
        ));
    }
    let options = words
        .values
        .keys()
        .map(|at| format!("'{at}'"))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "# airk completion for fish. Load it with: airk completion fish | source\nfunction __airk_next\n  set -l at ''\n  set -l last ''\n  for word in (commandline -opc)[2..-1]\n    set last $word\n    if contains -- \"$at $word\" {paths}\n      set at \"$at $word\"\n    end\n  end\n  if contains -- \"$at $last\" {options}\n    set at \"$at $last\"\n  end\n  switch \"$at\"\n{cases}  end\nend\ncomplete -c airk -a '(__airk_next)'\n"
    )
}

fn powershell(words: &Words) -> String {
    let table = |rows: &BTreeMap<String, Vec<String>>| {
        rows.iter()
            .map(|(at, next)| format!("    '{at}' = '{}'\n", joined(next)))
            .collect::<String>()
    };
    format!(
        "# airk completion for PowerShell. Load it with: airk completion powershell | Out-String | Invoke-Expression\nRegister-ArgumentCompleter -Native -CommandName airk -ScriptBlock {{\n  param($wordToComplete, $commandAst, $cursorPosition)\n  $commands = @{{\n{}  }}\n  $values = @{{\n{}  }}\n  $typed = @($commandAst.CommandElements | Select-Object -Skip 1 |\n    Where-Object {{ $_.Extent.EndOffset -lt $cursorPosition }} | ForEach-Object {{ $_.ToString() }})\n  $at = ''\n  foreach ($word in $typed) {{\n    if ($commands.ContainsKey(\"$at $word\")) {{ $at = \"$at $word\" }}\n  }}\n  $next = $commands[$at]\n  if ($typed.Count -gt 0 -and $values.ContainsKey(\"$at $($typed[-1])\")) {{\n    $next = $values[\"$at $($typed[-1])\"]\n  }}\n  $next -split ' ' | Where-Object {{ $_ -and $_.StartsWith($wordToComplete) }} |\n    ForEach-Object {{ [System.Management.Automation.CompletionResult]::new($_) }}\n}}\n",
        table(&words.commands),
        table(&words.values),
    )
}

#[cfg(test)]
mod tests;
