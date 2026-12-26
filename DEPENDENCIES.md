# Dependencies

AVA's code is licensed under GPL-3.0-or-later. Every dependency below has a licence compatible with
it. Each one is here for a reason, given beside it; a new dependency is added only with its licence
and its reason recorded here.

## The Rust crate (`rust/`)

| Crate | Version | Licence | Why |
|---|---|---|---|
| `rand_chacha` | 0.9 | MIT OR Apache-2.0 | The random streams of the metric set: ChaCha20, addressable by (seed, split, scale, purpose, draw), with no randomness from the operating system. |
| `sha2` | 0.10 | MIT OR Apache-2.0 | The key of each stream (SHA-256 of the metric set's ID, the seed and the split), and the checksum of the data recorded with each result. |
| `libm` | 0.2 | MIT | Maths functions that give the same result on every platform, so a seed gives the same draws everywhere. |
| `serde` | 1 | MIT OR Apache-2.0 | Results as JSON. |
| `serde_json` | 1 | MIT OR Apache-2.0 | Results as JSON; every number reads back bit for bit (`float_roundtrip`). |
| `thiserror` | 2 | MIT OR Apache-2.0 | Typed errors that name the input at fault. |
| `rayon` | 1.12 | MIT OR Apache-2.0 | The simulated populations drawn on every core (feature `parallel`, on by default). Every draw has its own stream, so results do not depend on the number of threads. |

The crate is published as source: these crates, and the ones they use, are fetched when it is
built.

## The Python package (`python/`)

The package is the Rust crate compiled with PyO3 into one extension, `applyverbalautopsy._engine`.

| Crate | Version | Licence | Why |
|---|---|---|---|
| `pyo3` | 0.30 | MIT OR Apache-2.0 | The Python extension: arguments and results between Python and Rust. Built for Python's stable ABI from 3.10, so one wheel per platform serves every Python version. |
| `pythonize` | 0.30 | MIT | Results (Rust values) as Python dicts and lists. |
| `serde`, `serde_json` | 1 | MIT OR Apache-2.0 | As above. |

The wheels contain the compiled crates, so their notices travel with them:
`python/THIRD-PARTY-NOTICES`, written by `tools/third_party_notices.py` from `Cargo.lock` (every
crate there is used under the MIT licence). The package needs no other Python package to run.

Build and test only (not shipped):

| Tool | Licence | Why |
|---|---|---|
| maturin | MIT OR Apache-2.0 | Builds the wheels and the source distribution. |
| pytest | MIT | Runs the tests. |
| numpy | BSD-3-Clause (its wheels add 0BSD, MIT, Zlib and CC0-1.0 parts) | The parity tests, and the Python reference. |
| hatchling | MIT | Builds the Python reference (`reference/ava-metrics`), which is never published. |

## The R package (`r/`)

The package is the Rust crate compiled with extendr into the package's library. Its Rust code
(`r/src/rust`) converts arguments and results and does nothing else.

| Crate | Version | Licence | Why |
|---|---|---|---|
| `extendr-api` | 0.9 | MIT | The R extension: arguments and results between R and Rust, and the entry points R calls. With its feature `serde`, results (Rust values) become R lists and vectors. |
| `serde`, `serde_json` | 1 | MIT OR Apache-2.0 | As above. |

The package is distributed as source, and compiled when it is installed: the crates are fetched
then, with the engine itself (`applyverbalautopsy`, from crates.io, at exactly the package's
version). A compiled copy contains the crates, so their notices travel with it:
`r/inst/THIRD-PARTY-NOTICES`, written by `tools/third_party_notices.py` from
`r/src/rust/Cargo.lock`. The package needs no other R package to run.

Build and test only (not shipped):

| Tool | Licence | Why |
|---|---|---|
| rextendr | MIT | Made the package's build files (`configure`, `Makevars.in`, `src/entrypoint.c`, `tools/`), which are kept as it wrote them. |
| roxygen2 | MIT | Writes the help pages and `NAMESPACE` from the comments in `R/`. |
| devtools | MIT | Builds the package in place and runs the tests during development. |
| testthat | MIT | Runs the tests. |
| jsonlite | MIT | Reads the JSON records in the tests. |
| renv | MIT | Keeps the development packages in a library of the project's own (`r/renv.lock`). |

## The Python reference (`reference/ava-metrics`)

Its one dependency is numpy (BSD-3-Clause, with 0BSD, MIT, Zlib and CC0-1.0 parts). The reference is
the second implementation of the metric set, which the tests compare the engine against. It is not
published.
