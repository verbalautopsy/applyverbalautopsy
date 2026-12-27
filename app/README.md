# The AVA desktop program

AVA ("apply verbal autopsy") turns verbal autopsy (VA) data into causes of death, with the InterVA5 and InSilicoVA
methods. This folder holds the program's source. To use AVA, download it from [verbalautopsy.org](https://verbalautopsy.org) or from this repository's
[releases](https://github.com/verbalautopsy/applyverbalautopsy/releases). [`packaging/READ-ME.txt`](packaging/READ-ME.txt)
says how to install it.

## What it does

1. Opens a CSV, text or Excel file of VA data and works out which questionnaire it came from: WHO 2016, WHO 2012, or a file already
   converted to the methods' own indicators.
2. Checks the file, says what is wrong with it, and lets you correct it in the program.
3. Converts and checks the answers, and lists every answer it removes and every record it leaves out, with the
   reason.
4. Runs InterVA5 or InSilicoVA.
5. Shows and saves the results: the cause-specific mortality fractions (CSMFs) as a plot and a table, for all deaths or by age and sex; each
   death's causes; and your own file with notes and causes added.

AVA is a pre-release, for testing and refinement on the way to version 1.0.0. Until then, please don't rely on AVA alone for results you will publish or act on.

AVA is one program, written in Rust. It needs no R, Java or Python and no internet connection. Your data stay on your computer.

## How it works

[How AVA works](../docs/how-ava-works.md) gives the equations and the steps of each algorithm. The same page is in the program's Guide.
AVA does some things differently from the existing software, and the page marks each place with "AVA differs".

[Items for consideration in the openVA software](../docs/items-for-consideration.md) lists what came up in the existing packages while
AVA was written, with a number for each, such as IFC-164. AVA's source writes the same number as F-164. Numbers such as DR-030 are for the
places where AVA differs. Some comments in the source also name notes that are not in this repository.

## How it was written

- AVA's code is new, written in Rust from the published papers and the WHO questionnaires. No code of the existing software was copied or translated.
- InSilicoVA's model was first built from its paper alone, without sight of the existing R and Java code. The existing packages were then run and read, to compare results, to look closely at items for consideration, and to settle rules that the papers do not state.
- The experts' table, the check's rules and the conversion tables come from the existing packages, with adjustments. AVA would not exist without them. Their authors are named in [`NOTICE`](NOTICE), with thanks.

## Build it

With [Rust](https://rustup.rs):

```text
cargo run --release -p ava-app         # start AVA
cargo test --workspace --release       # run the tests
cargo run -p ava-package               # make the download for your system, in dist/
```

- On Linux without a graphics driver, leave out the window's tests: `--exclude ava-app`.
- On Windows, `ava-package` needs [Inno Setup 6](https://jrsoftware.org/isinfo.php).
- The first build downloads the Rust libraries that `Cargo.lock` names.

The tests compare AVA with the R packages InterVA5 1.1.4 and InSilicoVA 1.4.2 on their own example of 200 made-up
records ([`fixtures`](fixtures)).

| Folder | What it holds |
|---|---|
| `crates/ava-app` | the window: pages, guide, worked examples |
| `crates/ava-intake` | reading a file and recognising its questionnaire |
| `crates/ava-transform` | converting the answers to indicators |
| `crates/ava-check` | the data check |
| `crates/ava-interva`, `crates/ava-insilico` | the two methods |
| `crates/ava-stats` | random numbers and distributions |
| `crates/ava-output` | tables, plots and saved files |
| `crates/ava-core`, `crates/ava-data` | records, results, and the experts' table |
| `data` | the tables the program is built with, and [their licences](data/LICENSES.md) |
| `packaging` | making the downloads |

## Authors and contributors

| Person | Roles | Details |
|---|---|---|
| Samuel J. Clark | aut, cre, cph | Department of Sociology, The Ohio State University; ORCID [0000-0002-4929-6231](https://orcid.org/0000-0002-4929-6231); work@samclark.net |

The roles are R's (aut, cre, cph). The authors of the work AVA builds on hold the copyright in that work and are not involved in
AVA; [`NOTICE`](NOTICE) names them.

Developed with the assistance of Claude (Anthropic) as a research assistant; every scientific and software development
decision is the author's, and the author reviewed everything it produced.

## Licence

© 2026 Samuel J. Clark. GPL-3.0-or-later for AVA's own code. The tables from InterVA5 are under GPL-3, so the program as a whole can be passed on
under version 3; see [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE). The AVA name and logo are not covered
by the GPL.
