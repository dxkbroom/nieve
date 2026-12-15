"""Measure cold FuseVM CLI workloads."""

from pathlib import Path
from statistics import median
import subprocess
from time import perf_counter

root = Path(__file__).resolve().parents[2]
binary = root / "target/release/nieve"
runs = 30
workloads = {
    "hello": ("run", "examples/run/hello.nv"),
    "fizzbuzz": ("run", "examples/run/fizzbuzz.nv"),
    "loop": ("run", "examples/bench/loop.nv"),
    "fib": ("run", "examples/bench/fib.nv"),
    "tests": ("test", "examples/test"),
}

print("workload,runs,median_ms,min_ms,max_ms", flush=True)
for name, workload in workloads.items():
    samples = []
    for _ in range(runs):
        started = perf_counter()
        subprocess.run(
            [binary, *workload],
            cwd=root,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            check=True,
        )
        samples.append((perf_counter() - started) * 1000)
    print(
        f"{name},{runs},{median(samples):.2f},{min(samples):.2f},{max(samples):.2f}",
        flush=True,
    )
