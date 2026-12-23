# Scripts

Each script's own header (or `--help`) says how to run it. Scratch probes stay in `claude-debug/`, untracked; one that is needed twice moves here.

## Checks

| Script | What it does |
| --- | --- |
| `gate.sh` | CI's gate on this machine, on scratch state, every stage or the ones named |
| `check-core-toolkit-free.sh`, `check-hash-gates.sh`, `check-shared-copies.sh` | Single gates, run by CI |
| `check-private-strings.sh` | No private names in tracked files (local only) |
| `wheel-test.sh` | The Python SDK's wheel, installed with no checkout, makes and runs an engine |
| `mutate.py` | Breaks one behaviour at a time and sees that its test fails |
| `flaky.py` | Runs a command many times, under load if asked, and counts failures |

## Driving the apps

| Script | What it does |
| --- | --- |
| `control.py` | Calls a running editor or Plummer over its control port; also a module |
| `diff-replies.py` | Compares two folders of replies saved by `control.py --save` |
| `mac-launch.sh` | Launches the built Mac app's scripted copy on scratch state and runs a driver against it |
| `mac-ax.swift` | A Mac process's windows, tooltips and menus from outside, and input to it alone |
| `mcp-probe.py` | Tools, commands and calls of a craft's MCP server; every pack's app version |
| `pixdiff.py` | How two pictures differ |
| `wait-quiet.sh` | Waits for a quiet, unlocked Mac before a timing run |
| `scratch-env.sh` | Sourced: the store, marks, run and craft root in scratch |

## Windows guest

| Script | What it does |
| --- | --- |
| `win-guest.sh` | Runs PowerShell on the guest and copies files, through a hop host if there is one |
| `win-sync.sh` | Puts this checkout's changes on the guest's clone |
| `windows/build.ps1`, `windows/kit-test.ps1` | Build Plummer; run the kit's tests |
| `windows/conform-app.ps1` | The conformance suite against a built or installed Plummer |
| `windows/verify-installer.ps1` | The zip and installer: contents, install, uninstall |

## Releases and generated files

| Script | What it does |
| --- | --- |
| `publish-crates.py` | Publishes the crates in dependency order (a plan only, without `--publish`) |
| `acknowledgements.sh` | The Rust crates' licences |
| `fixtures/handle_vectors.py`, `fixtures/memo_vectors.py`, `fixtures/slice_vectors.py` | The vectors in `crates/proto/fixtures/` |
| `fixtures/colour_matrices.py` | `crates/array/src/colour/matrices.rs` |
| `fixtures/text_schema_golden.py` | The Python text engine's golden schema |
| `fixtures/check_schema.py` | Example messages against `crates/proto/schema/protocol2.json` |

The generators of the array engine's and the colour spaces' reference outputs are still in `claude-debug/` (`math_fixtures_gen.py`, `filters_fixtures_gen.py`, `generate_fixtures_gen.py`, `color_fixtures_gen.py`): they import the research software, whose names stay out of tracked files.
