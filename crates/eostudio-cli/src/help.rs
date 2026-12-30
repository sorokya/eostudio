//! Command-line help texts.
//!
//! Every help view (the overview, a command, a two-part command and a group
//! such as `import`) is rendered from the single table below so they cannot
//! drift apart.

/// One option shown in a command's help.
#[derive(Debug, Clone, Copy)]
pub struct OptionHelp {
    pub flag: &'static str,
    pub description: &'static str,
}

/// Help for one leaf command.
#[derive(Debug, Clone, Copy)]
pub struct CommandHelp {
    /// Command path without the program name, for example `import vanilla`.
    pub name: &'static str,
    pub usage: &'static str,
    pub summary: &'static str,
    pub options: &'static [OptionHelp],
    pub examples: &'static [&'static str],
}

/// Help for a command with formats under it (`import`, `export`, `roundtrip`).
#[derive(Debug, Clone, Copy)]
pub struct GroupHelp {
    pub name: &'static str,
    pub usage: &'static str,
    pub summary: &'static str,
}

const HELP_OPTION: OptionHelp = OptionHelp {
    flag: "-h, --help",
    description: "print this help and exit (default: off)",
};

const COMMON_IMPORT_OPTIONS: &[OptionHelp] = &[
    OptionHelp {
        flag: "--preset 0.3.x|0.0.28",
        description: "game version of a new project (default: 0.3.x)",
    },
    OptionHelp {
        flag: "--conflicts skip|overwrite",
        description: "keep or replace records that already exist (default: skip)",
    },
];

const COMMANDS: &[CommandHelp] = &[
    CommandHelp {
        name: "new",
        usage: "eostudio-cli new <dir> [options]",
        summary: "Create a new project folder.",
        options: &[
            OptionHelp {
                flag: "--preset 0.3.x|0.0.28",
                description: "game version of the project (default: 0.3.x)",
            },
            OptionHelp {
                flag: "--name N",
                description: "project name shown in the app (default: the folder name)",
            },
        ],
        examples: &[
            "eostudio-cli new ./my-world",
            "eostudio-cli new ./my-world --preset 0.0.28 --name \"My World\"",
        ],
    },
    CommandHelp {
        name: "import vanilla",
        usage: "eostudio-cli import vanilla <src_dir> <project_dir> [options]",
        summary: "Import a Vanilla server folder into a project.",
        options: &[
            COMMON_IMPORT_OPTIONS[0],
            OptionHelp {
                flag: "--detect",
                description: "work out the game version from the files (default: off)",
            },
            COMMON_IMPORT_OPTIONS[1],
            OptionHelp {
                flag: "--builtin-arenas",
                description: "also import the five arenas built into the original server (default: off)",
            },
        ],
        examples: &[
            "eostudio-cli import vanilla ./server ./my-world",
            "eostudio-cli import vanilla ./server ./my-world --detect",
        ],
    },
    CommandHelp {
        name: "import client",
        usage: "eostudio-cli import client <src_dir> <project_dir> [options]",
        summary: "Import a client folder into a project.",
        options: &[COMMON_IMPORT_OPTIONS[0], COMMON_IMPORT_OPTIONS[1]],
        examples: &[
            "eostudio-cli import client ./client ./my-world",
            "eostudio-cli import client ./client ./my-world --conflicts overwrite",
        ],
    },
    CommandHelp {
        name: "import eoserv",
        usage: "eostudio-cli import eoserv <src_dir> <project_dir> [options]",
        summary: "Import an EOSERV or etheos data folder into a project.",
        options: &[
            COMMON_IMPORT_OPTIONS[0],
            COMMON_IMPORT_OPTIONS[1],
            OptionHelp {
                flag: "--loss-json FILE",
                description: "save the list of things that could not be carried over exactly (default: no file)",
            },
        ],
        examples: &[
            "eostudio-cli import eoserv ./data ./my-world",
            "eostudio-cli import eoserv ./data ./my-world --loss-json loss.json",
        ],
    },
    CommandHelp {
        name: "import deep",
        usage: "eostudio-cli import deep <src_dir> <project_dir> [options]",
        summary: "Import a Deep (EoPub) data folder into a project.",
        options: &[
            COMMON_IMPORT_OPTIONS[0],
            OptionHelp {
                flag: "--detect",
                description: "work out the game version from the files (default: off)",
            },
            COMMON_IMPORT_OPTIONS[1],
            OptionHelp {
                flag: "--loss-json FILE",
                description: "save the list of things that could not be carried over exactly (default: no file)",
            },
        ],
        examples: &[
            "eostudio-cli import deep ./data ./my-world --detect",
            "eostudio-cli import deep ./data ./my-world --loss-json loss.json",
        ],
    },
    CommandHelp {
        name: "import reoserv",
        usage: "eostudio-cli import reoserv <src_dir_or_file> <project_dir> [options]",
        summary: "Import a REOSERV folder or Arenas.ron/arenas.toml into a project.",
        options: &[
            COMMON_IMPORT_OPTIONS[0],
            COMMON_IMPORT_OPTIONS[1],
            OptionHelp {
                flag: "--loss-json FILE",
                description: "save the list of things that could not be carried over exactly (default: no file)",
            },
        ],
        examples: &[
            "eostudio-cli import reoserv ./reoserv ./my-world",
            "eostudio-cli import reoserv ./config/Arenas.ron ./my-world",
        ],
    },
    CommandHelp {
        name: "export reoserv",
        usage: "eostudio-cli export reoserv <project_dir> <out_dir> [options]",
        summary: "Export a project as a REOSERV folder.",
        options: &[
            OptionHelp {
                flag: "--loss-json FILE",
                description: "save the list of things that could not be carried over exactly (default: no file)",
            },
            OptionHelp {
                flag: "--allow-errors",
                description: "write files and exit successfully even when some records can't be read (default: off)",
            },
        ],
        examples: &[
            "eostudio-cli export reoserv ./my-world ./out",
            "eostudio-cli export reoserv ./my-world ./out --loss-json loss.json",
        ],
    },
    CommandHelp {
        name: "export vanilla",
        usage: "eostudio-cli export vanilla <project_dir> <out_dir> [options]",
        summary: "Export a project as a Vanilla server folder.",
        options: &[OptionHelp {
            flag: "--allow-errors",
            description: "write files and exit successfully even when some records can't be read (default: off)",
        }],
        examples: &[
            "eostudio-cli export vanilla ./my-world ./out",
            "eostudio-cli export vanilla ./my-world ./out --allow-errors",
        ],
    },
    CommandHelp {
        name: "export client",
        usage: "eostudio-cli export client <project_dir> <out_dir> [options]",
        summary: "Export a project as a client folder.",
        options: &[OptionHelp {
            flag: "--allow-errors",
            description: "write files and exit successfully even when some records can't be read (default: off)",
        }],
        examples: &[
            "eostudio-cli export client ./my-world ./out",
            "eostudio-cli export client ./my-world ./out --allow-errors",
        ],
    },
    CommandHelp {
        name: "export eoserv",
        usage: "eostudio-cli export eoserv <project_dir> <out_dir> [options]",
        summary: "Export a project as an EOSERV or etheos data folder.",
        options: &[
            OptionHelp {
                flag: "--loss-json FILE",
                description: "save the list of things that could not be carried over exactly (default: no file)",
            },
            OptionHelp {
                flag: "--allow-errors",
                description: "write files and exit successfully even when some records can't be read (default: off)",
            },
        ],
        examples: &[
            "eostudio-cli export eoserv ./my-world ./out",
            "eostudio-cli export eoserv ./my-world ./out --loss-json loss.json",
        ],
    },
    CommandHelp {
        name: "export deep",
        usage: "eostudio-cli export deep <project_dir> <out_dir> [options]",
        summary: "Export a project as a Deep (EoPub) data folder.",
        options: &[
            OptionHelp {
                flag: "--loss-json FILE",
                description: "save the list of things that could not be carried over exactly (default: no file)",
            },
            OptionHelp {
                flag: "--allow-errors",
                description: "write files and exit successfully even when some records can't be read (default: off)",
            },
        ],
        examples: &[
            "eostudio-cli export deep ./my-world ./out",
            "eostudio-cli export deep ./my-world ./out --loss-json loss.json",
        ],
    },
    CommandHelp {
        name: "export client-drawing",
        usage: "eostudio-cli export client-drawing <project_dir> <out_dir> [options]",
        summary: "Export the editable client drawing values.",
        options: &[
            OptionHelp {
                flag: "--format json|ini|toml|c|rust|all",
                description: "output format (default: json)",
            },
            OptionHelp {
                flag: "--changed-only",
                description: "write only values that differ from the game defaults (default: off)",
            },
            OptionHelp {
                flag: "--categories a,b,c",
                description: "comma-separated category keys to include (default: all categories)",
            },
        ],
        examples: &[
            "eostudio-cli export client-drawing ./my-world ./out",
            "eostudio-cli export client-drawing ./my-world ./out --format all --changed-only",
        ],
    },
    CommandHelp {
        name: "build",
        usage: "eostudio-cli build <project_dir> [<target>|--all] [options]",
        summary: "Build one named target or every target in order.",
        options: &[
            OptionHelp {
                flag: "--all",
                description: "build every target in order (default: off; give a target name instead)",
            },
            OptionHelp {
                flag: "--allow-errors",
                description: "write output even when validation finds errors (default: off)",
            },
            OptionHelp {
                flag: "--allow-outside",
                description: "write output into a folder outside the project (default: off)",
            },
        ],
        examples: &[
            "eostudio-cli build ./my-world vanilla",
            "eostudio-cli build ./my-world --all",
        ],
    },
    CommandHelp {
        name: "migrate-db",
        usage: "eostudio-cli migrate-db <db> <mapping.json>",
        summary: "Rewrite packed SQLite player ids from a mapping.",
        options: &[],
        examples: &["eostudio-cli migrate-db ./game.db ./mapping.json"],
    },
    CommandHelp {
        name: "roundtrip vanilla",
        usage: "eostudio-cli roundtrip vanilla <src_dir>",
        summary: "Import, save, load, export and compare a Vanilla server folder byte for byte.",
        options: &[],
        examples: &["eostudio-cli roundtrip vanilla ./server"],
    },
    CommandHelp {
        name: "roundtrip client",
        usage: "eostudio-cli roundtrip client <src_dir>",
        summary: "Import, save, load, export and compare a client folder byte for byte.",
        options: &[],
        examples: &["eostudio-cli roundtrip client ./client"],
    },
    CommandHelp {
        name: "roundtrip eoserv",
        usage: "eostudio-cli roundtrip eoserv <src_dir> [options]",
        summary: "Import, save, load, export and compare an EOSERV data folder byte for byte.",
        options: &[OptionHelp {
            flag: "--loss-json FILE",
            description: "save the list of things that could not be carried over exactly (default: no file)",
        }],
        examples: &[
            "eostudio-cli roundtrip eoserv ./data",
            "eostudio-cli roundtrip eoserv ./data --loss-json loss.json",
        ],
    },
    CommandHelp {
        name: "roundtrip deep",
        usage: "eostudio-cli roundtrip deep <src_dir> [options]",
        summary: "Import, save, load, export and compare a Deep data folder byte for byte.",
        options: &[OptionHelp {
            flag: "--loss-json FILE",
            description: "save the list of things that could not be carried over exactly (default: no file)",
        }],
        examples: &[
            "eostudio-cli roundtrip deep ./data",
            "eostudio-cli roundtrip deep ./data --loss-json loss.json",
        ],
    },
    CommandHelp {
        name: "roundtrip reoserv",
        usage: "eostudio-cli roundtrip reoserv <src_dir> [options]",
        summary: "Import, save, load, export and compare REOSERV files byte for byte.",
        options: &[OptionHelp {
            flag: "--loss-json FILE",
            description: "save the list of things that could not be carried over exactly (default: no file)",
        }],
        examples: &[
            "eostudio-cli roundtrip reoserv ./reoserv",
            "eostudio-cli roundtrip reoserv ./config/Arenas.ron --loss-json loss.json",
        ],
    },
    CommandHelp {
        name: "schema-update",
        usage: "eostudio-cli schema-update <project_dir> [options]",
        summary: "Update project schemas from a preset with additive changes.",
        options: &[
            OptionHelp {
                flag: "--preset P",
                description: "preset to update from (default: the project's current preset)",
            },
            OptionHelp {
                flag: "--dry-run",
                description: "show the changes without writing them (default: off)",
            },
        ],
        examples: &[
            "eostudio-cli schema-update ./my-world",
            "eostudio-cli schema-update ./my-world --preset 0.3.x --dry-run",
        ],
    },
    CommandHelp {
        name: "validate",
        usage: "eostudio-cli validate <project_dir> [options]",
        summary: "Validate a project and report problems.",
        options: &[OptionHelp {
            flag: "--json",
            description: "write the problems as JSON (default: off)",
        }],
        examples: &[
            "eostudio-cli validate ./my-world",
            "eostudio-cli validate ./my-world --json",
        ],
    },
    CommandHelp {
        name: "survey",
        usage: "eostudio-cli survey <server_dir> <client_dir>",
        summary: "Print markdown survey tables for a server and client folder.",
        options: &[],
        examples: &["eostudio-cli survey ./server ./client"],
    },
    CommandHelp {
        name: "gui-check",
        usage: "eostudio-cli gui-check [folder] [options]",
        summary: "Check built-in or project GUI data.",
        options: &[
            OptionHelp {
                flag: "--strict",
                description: "fail when any finding is reported (default: off)",
            },
            OptionHelp {
                flag: "--no-bitmaps",
                description: "skip bitmap checks (default: off)",
            },
            OptionHelp {
                flag: "--preset 0.3.x|0.0.28",
                description: "game version of the built-in GUI data (default: 0.3.x)",
            },
            OptionHelp {
                flag: "--client DIR",
                description: "client folder with gfx (default: the test data client when available)",
            },
        ],
        examples: &[
            "eostudio-cli gui-check",
            "eostudio-cli gui-check ./my-world --no-bitmaps",
        ],
    },
    CommandHelp {
        name: "gui-compare",
        usage: "eostudio-cli gui-compare <reference_dir> [options]",
        summary: "Compare GUI previews with client captures.",
        options: &[
            OptionHelp {
                flag: "--screen KEY",
                description: "compare only one screen (default: all screens)",
            },
            OptionHelp {
                flag: "--out DIR",
                description: "folder for the comparison report (default: target/gui-compare)",
            },
            OptionHelp {
                flag: "--gfx DIR",
                description: "client gfx folder (default: the test data client gfx when available)",
            },
            OptionHelp {
                flag: "--preset 0.3.x|0.0.28",
                description: "game version of the built-in GUI data (default: 0.3.x)",
            },
            OptionHelp {
                flag: "--strict",
                description: "fail when a capture differs (default: off)",
            },
        ],
        examples: &["eostudio-cli gui-compare ./reference --gfx ./client/gfx"],
    },
    CommandHelp {
        name: "gui-export",
        usage: "eostudio-cli gui-export (<project_dir> <out_dir> | --builtin <out_dir>) [options]",
        summary: "Export resolved GUI data, sprites, schemas, guide and example.",
        options: &[
            OptionHelp {
                flag: "--format json|xml",
                description: "output format (default: json)",
            },
            OptionHelp {
                flag: "--pictures parts|sheet",
                description: "picture layout (default: parts)",
            },
            OptionHelp {
                flag: "--all-sprites",
                description: "export every sprite instead of used sprites only (default: off)",
            },
            OptionHelp {
                flag: "--include-pictures",
                description: "add sample item, spell and NPC pictures (default: off; aliases: --include-item-pictures, --item-pictures, --game-pictures)",
            },
            OptionHelp {
                flag: "--no-include-pictures",
                description: "turn off --include-pictures (default: off)",
            },
            OptionHelp {
                flag: "--previews",
                description: "include GUI previews (default: off)",
            },
            OptionHelp {
                flag: "--no-previews",
                description: "leave out previews (default: off)",
            },
            OptionHelp {
                flag: "--no-guide",
                description: "leave out GUIDE.md (default: off; the guide is included)",
            },
            OptionHelp {
                flag: "--no-example",
                description: "leave out the example viewer (default: off; the example is included)",
            },
            OptionHelp {
                flag: "--builtin",
                description: "export built-in GUI data without a project (default: off)",
            },
            OptionHelp {
                flag: "--preset 0.3.x|0.0.28",
                description: "game version of built-in data (default: 0.3.x)",
            },
            OptionHelp {
                flag: "--client DIR",
                description: "client folder with gfx and data (default: none)",
            },
        ],
        examples: &[
            "eostudio-cli gui-export ./my-world ./out",
            "eostudio-cli gui-export --builtin ./out --format xml --include-pictures",
        ],
    },
    CommandHelp {
        name: "merge-ids",
        usage: "eostudio-cli merge-ids <base> <ours> <theirs> [<marker-size> <path>]",
        summary: "Merge ids.lock.toml as a git merge driver.",
        options: &[],
        examples: &[
            "eostudio-cli merge-ids base.toml ours.toml theirs.toml",
            "git config merge.eostudio-ids.driver \"eostudio-cli merge-ids %O %A %B %L %P\"",
        ],
    },
    CommandHelp {
        name: "help",
        usage: "eostudio-cli help <command>",
        summary: "Show help for one command.",
        options: &[],
        examples: &[
            "eostudio-cli help import client",
            "eostudio-cli help export deep",
        ],
    },
];

const GROUPS: &[GroupHelp] = &[
    GroupHelp {
        name: "import",
        usage: "eostudio-cli import <format> <src_dir> <project_dir> [options]",
        summary: "Import a server or client folder into a project.",
    },
    GroupHelp {
        name: "export",
        usage: "eostudio-cli export <format> <project_dir> <out_dir> [options]",
        summary: "Export a project as server or client files.",
    },
    GroupHelp {
        name: "roundtrip",
        usage: "eostudio-cli roundtrip <format> <src_dir> [options]",
        summary: "Import, save, load, export and compare a folder byte for byte.",
    },
];

/// Renders the top-level overview from the same table used for command help.
pub fn overview() -> String {
    let mut out = String::from("usage: eostudio-cli <command> [options]\n\ncommands:\n");
    for command in COMMANDS {
        let invocation = command
            .usage
            .strip_prefix("eostudio-cli ")
            .unwrap_or(command.usage);
        out.push_str(&format!("  {invocation}\n      {}\n", command.summary));
    }
    out.push_str("\noptions:\n");
    out.push_str("  -V, --version  print the version\n");
    out.push_str("  -h, --help     print this help\n");
    out
}

/// Finds a leaf command by its path, accepting the `export client-drawing`
/// spelling aliases the command itself accepts.
pub fn find_command(name: &str) -> Option<&'static CommandHelp> {
    let normalized = match name {
        "export client_drawing" | "export drawing" => "export client-drawing",
        other => other,
    };
    COMMANDS.iter().find(|command| command.name == normalized)
}

fn find_group(name: &str) -> Option<&'static GroupHelp> {
    GROUPS.iter().find(|group| group.name == name)
}

fn render_command(command: &CommandHelp) -> String {
    let mut out = format!(
        "usage: {}\n\n{}\n\noptions:\n",
        command.usage, command.summary
    );
    for option in command.options {
        out.push_str(&format!(
            "  {}\n      {}\n",
            option.flag, option.description
        ));
    }
    out.push_str(&format!(
        "  {}\n      {}\n",
        HELP_OPTION.flag, HELP_OPTION.description
    ));
    if !command.examples.is_empty() {
        out.push_str("\nexamples:\n");
        for example in command.examples {
            out.push_str(&format!("  {example}\n"));
        }
    }
    out
}

fn render_group(group: &GroupHelp) -> String {
    let mut out = format!("usage: {}\n\n{}\n", group.usage, group.summary);
    let prefix = format!("{} ", group.name);
    for command in COMMANDS
        .iter()
        .filter(|command| command.name.starts_with(&prefix))
    {
        out.push_str(&format!("\n{}:\n", command.name));
        out.push_str(&render_command(command));
    }
    out
}

/// Renders help for a command path (`["import", "client"]` or `["new"]`).
pub fn render_topic(tokens: &[String]) -> Option<String> {
    let joined = tokens.join(" ");
    if let Some(command) = find_command(&joined) {
        return Some(render_command(command));
    }
    if tokens.len() == 1
        && let Some(group) = find_group(&tokens[0])
    {
        return Some(render_group(group));
    }
    None
}

/// Whether `command` is a top-level command name known to the CLI.
pub fn is_group(name: &str) -> bool {
    find_group(name).is_some()
}
