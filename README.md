# p2000

Read recent Dutch P2000 pager alerts from Alarmeringen.nl in your terminal. Each lookup makes one request to the feed for the selected region and service. Reports keep the original Dutch titles and show publication times in Europe/Amsterdam, including the UTC offset.

Install with Cargo or uv.

```sh
cargo install --locked p2000
# or
uv tool install p2000
```

```sh
p2000
p2000 latest --region utrecht --service brandweer --limit 5
p2000 regions
p2000 --region all --service trauma --json
```

The first run shows up to ten nationwide alerts. To set a default region, create `~/.config/p2000/config.toml` with the following content. If `XDG_CONFIG_HOME` is an absolute path, use `$XDG_CONFIG_HOME/p2000/config.toml` instead.

```toml
region = "utrecht"
```

`p2000 regions` lists every accepted regional slug. An explicit `--region` takes precedence even if the config is invalid. Use `--region all` for the nationwide feed. Available services are `brandweer`, `politie`, `ambulance`, `knrm`, and nationwide-only `trauma`. Omitting the service selects all services. The region and service in the report identify the requested feed.

The PyPI release includes native wheels for macOS on Apple Silicon and Intel, and Linux on ARM64 and x86-64 with glibc 2.35 or newer. Building from the source distribution requires Rust and Cargo.

## Follow new alerts

```sh
p2000 watch --region utrecht --service brandweer
p2000 watch --region all --count 5 --json
```

Watch takes an initial snapshot, then checks the same RSS feed every 60 seconds. It prints newly observed alerts oldest first, preserving feed order for equal timestamps. Use `latest` to read the current snapshot. Press Ctrl+C to stop, or use `--count` to stop after a positive number of new alerts. A quiet feed can take any amount of time to reach that count. The region, service and configuration rules match `latest`.

In a pipe or with `--json`, each line is a complete JSON object with `alert` and `source`. Output is flushed after each alert. Watch remembers the last four distinct nonempty snapshots to suppress repeats, using the GUID, the link, or the publication time, title and description when neither identifier is present. A restarted watch establishes a fresh baseline.

The provider retains a finite window. Alerts that appear and disappear between checks can be missed. When consecutive nonempty snapshots have no entries in common, watch writes a `possible_gap` warning to stderr and continues. A fetch or feed error ends the command with the usual exit code. Records already written remain valid.

## Output and scripts

Output is text on a terminal and JSON in a pipe. Select either with `-o text`, `-o json`, or `--json`. Run `p2000 schema` for the full command, output, and error contract. Generate shell completions with, for example, `p2000 completions zsh`.

Each `latest` JSON report includes the feed URL and license, the number of available items before limiting, and the returned alerts. Items with equal publication times retain their order in the feed. Each alert carries its title, publication time and, when supplied, its description, item link, and GUID. Missing optional values are JSON `null`. The provider controls how far back each snapshot reaches. An empty feed says only that this source currently lists zero items for the selected scope.

| Exit | Meaning |
| --- | --- |
| 0 | Alerts returned, watch count reached or consumer closed the pipe, or offline command completed |
| 1 | Valid empty feed for `latest`, with a report on stdout |
| 2 | Config, network, HTTP, feed, or output error |
| 3 | Invalid invocation or unsupported combination of filters |
| 5 | Request timed out |

In JSON mode, failures emit an `error` object on stderr with `kind`, `message`, `exit_code`, and `retryable`. HTTP 429 and server errors are marked retryable. The CLI uses a ten-second request deadline and a 2 MiB decoded response limit.

## Development

`make check` runs formatting, Clippy, contract validation, and subprocess tests using local HTTP fixtures. Tests use Rust stable and Python 3 with its standard library on macOS or Linux. `make conformance` runs the installed clispec scorer against offline region discovery. The vendored clispec 0.3 candidate schema is pinned to commit `ee6aa486a3c7f3e859947ab178ad5ac0d5182ba6`. [Clispec schema](https://github.com/rvben/clispec/blob/ee6aa486a3c7f3e859947ab178ad5ac0d5182ba6/docs/schema/v0.3.json)

## Release

Run `vership release` for the initial version or `vership bump patch` for a patch. The tag workflow tests the source distribution and installs each native wheel before attaching the distributions to the GitHub release. Its action revisions and packaging backend are pinned so a tag uses the reviewed build and upload tools. The local post-push hook waits for that workflow, checks the artifact digests and publishes using the maintainer's Cargo and PyPI credentials. Use `make publish-registries` on the tagged commit to resume an interrupted upload.

The CLI source is MIT licensed. Alarmeringen.nl offers its RSS content under CC BY-NC-ND 3.0. Feed output identifies the provider and license. [Provider documentation](https://alarmeringen.nl/webfeeds.html) · [Feed license](https://creativecommons.org/licenses/by-nc-nd/3.0/)
