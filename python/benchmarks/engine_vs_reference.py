"""The Rust engine against the Python reference: speed, and calibration of the simulated scores.

    ~/.venvs/ava-python/bin/python python/benchmarks/engine_vs_reference.py timing [--one-core]
        [--tsv FILE]
    ~/.venvs/ava-python/bin/python python/benchmarks/engine_vs_reference.py calibration

timing: ``score`` on synthetic data of four sizes, with both rules. Each configuration runs three
times, the engine and the reference in turn, and the table gives the median and range of the
seconds (wall clock), the median CPU seconds, and the ratio of the median times (reference over
engine; above 1, the engine is faster). By default the engine simulates on every core
(``threads=None``) and numpy runs as installed. ``--one-core`` gives the engine ``threads=1`` and
holds numpy's linear algebra to one thread (set before numpy loads), so each side has one core.
``--tsv`` also writes every run, with the machine and the versions. Time on a quiet machine on
mains power.

calibration: joint gain on 40 seeds, standard design. For each simulated scale, z = (engine −
reference) / combined standard error. Unbiased and honestly reported simulation error give mean z
near 0 (its standard error is 1/sqrt(count)) and standard deviation near 1. One rule only, so
the values are independent (the two rules share populations within each implementation).

Results on an Apple M4 Max (16 cores, macOS 26.7.3, on mains power, nothing else running),
2026-12-14: engine 0.0.2 as a release wheel, Python 3.13.18, numpy 2.5.5; medians of three runs.

    timing, every core (about 14 busy): the engine 1.5 to 3.7 times faster than the reference
    for 400 deaths or more (0.03 to 0.08 s against 0.05 to 0.29 s), gaining as the data grow,
    and 2.1 times for 8 deaths;
    timing, one core each: the engine 2.3 to 5.6 times slower for 400 deaths or more (0.26 to
    0.65 s against 0.05 to 0.29 s), and 3.6 times for 8 deaths. The reference uses one core
    either way (its CPU time equals its wall time), so the engine's lead comes from running in
    parallel. On ARM, rand_chacha's ChaCha20 has no vector code.

Earlier figures from an Apple M1 Max (10 cores, 2026-12-13: 1.3 to 2.5 times faster on every
core, 3 to 5 times slower on one) came from single short runs and are withdrawn.

    calibration (Apple M1 Max, 2026-12-13): 160 z values, mean +0.036 (standard error 0.079),
    standard deviation 0.91.
"""

from __future__ import annotations

import os
import sys

ONE_CORE = "--one-core" in sys.argv
if ONE_CORE:  # before numpy loads, or its linear algebra keeps its own threads
    for name in (
        "OMP_NUM_THREADS",
        "OPENBLAS_NUM_THREADS",
        "VECLIB_MAXIMUM_THREADS",
        "MKL_NUM_THREADS",
        "NUMEXPR_NUM_THREADS",
    ):
        os.environ[name] = "1"

import datetime
import math
import pathlib
import platform
import statistics
import subprocess
import time

import ava_metrics as ref
import numpy as np

import applyverbalautopsy
from applyverbalautopsy import metrics as rs

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent / "tests"))
from test_parity import synthetic

SIZES = ((8, 3), (400, 7), (2000, 20), (10000, 30))
RUNS = 3
SEED = 5


def both(seed: int, n: int, J: int):
    causes, truth, calls, probs = synthetic(seed, n=n, J=J, absent=(J - 1,))
    return (
        rs.Deaths(causes, truth.tolist(), calls.tolist(), probs.tolist()),
        ref.Deaths(causes, truth, calls, probs),
    )


def timed(f):
    """f's result, wall-clock seconds and CPU seconds (every thread of this process)."""
    w, c = time.perf_counter(), time.process_time()
    out = f()
    return out, time.perf_counter() - w, time.process_time() - c


def machine() -> str:
    chip = platform.processor()
    if sys.platform == "darwin":
        chip = subprocess.run(
            ["sysctl", "-n", "machdep.cpu.brand_string"],
            check=False,
            capture_output=True,
            text=True,
        ).stdout.strip()
    return f"{chip}, {os.cpu_count()} cores, {platform.platform()}"


def once(side: str, r, p, rule: str, threads):
    """One score by the engine or the reference: its mean joint gain, wall and CPU seconds."""
    if side == "engine":
        res, wall, cpu = timed(lambda: rs.score(r, rule, SEED, threads=threads))
    else:
        res, wall, cpu = timed(lambda: ref.score(p, rule, SEED))
    return res.headline["jg_mean"], wall, cpu


def summary(runs: list[tuple[float, float]]) -> str:
    walls = [w for w, _ in runs]
    cpu = statistics.median(c for _, c in runs)
    return (
        f"{statistics.median(walls):7.3f} s ({min(walls):.3f} to {max(walls):.3f};"
        f" CPU {cpu:7.3f} s)"
    )


def timing() -> None:
    threads = 1 if ONE_CORE else None
    rows = []
    header = (
        f"# {datetime.datetime.now().isoformat(timespec='seconds')}; {machine()}; Python "
        f"{platform.python_version()}, numpy {np.__version__}, applyverbalautopsy "
        f"{applyverbalautopsy.__version__}, ava_metrics {ref.__version__}; "
        f"{'one core each' if ONE_CORE else 'engine on every core, numpy as installed'}"
    )
    print(header)
    for n, J in SIZES:
        r, p = both(1, n, J)
        for rule in ("counted", "summed"):
            got = {"engine": [], "reference": []}
            for run in range(1, RUNS + 1):
                for side in ("engine", "reference"):
                    jg, wall, cpu = once(side, r, p, rule, threads)
                    got[side].append((wall, cpu))
                    rows.append((n, J, rule, run, side, wall, cpu, jg))
            e, q = (statistics.median(w for w, _ in got[s]) for s in ("engine", "reference"))
            print(
                f"n={n:5d} J={J:2d} {rule:8s} engine {summary(got['engine'])}  reference"
                f" {summary(got['reference'])}  reference/engine {q / e:5.2f}"
            )
    if "--tsv" in sys.argv:
        path = pathlib.Path(sys.argv[sys.argv.index("--tsv") + 1])
        with path.open("w") as out:
            out.write(header + "\n")
            out.write("n\tJ\trule\trun\tside\twall_s\tcpu_s\tjs_mean\n")
            for row in rows:
                out.write("\t".join(str(v) for v in row) + "\n")


def calibration() -> None:
    r, p = both(11, 300, 6)
    zs: dict[float, list[float]] = {}
    for seed in range(40):
        a = rs.joint_gain(r, "summed", 2000 + seed)
        b = ref.joint_gain(p, "summed", 2000 + seed)
        for sa in a.scales:
            if not sa.exact:
                sb = b.at(sa.m)
                zs.setdefault(sa.m, []).append((sa.gain - sb.gain) / math.hypot(sa.se, sb.se))
    for m, v in zs.items():
        v = np.array(v)
        print(
            f"m={m:>6}: mean z {v.mean():+.2f} (se {1 / math.sqrt(len(v)):.2f}), sd {v.std(ddof=1):.2f}"
        )
    every = np.concatenate([np.array(v) for v in zs.values()])
    print(
        f"all {len(every)}: mean z {every.mean():+.3f} (se {1 / math.sqrt(len(every)):.3f}),"
        f" sd {every.std(ddof=1):.2f}"
    )


if __name__ == "__main__":
    which = sys.argv[1] if len(sys.argv) > 1 else "timing"
    {"timing": timing, "calibration": calibration}[which]()
