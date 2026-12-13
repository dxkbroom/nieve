"""Compare cold CLI workloads while the tree oracle is still available."""

import os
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

print("workload,engine,runs,median_ms,min_ms,max_ms", flush=True)
for name, workload in workloads.items():
    samples = {"tree": [], "vm": []}
    unavailable = set()
    for index in range(runs):
        engines = ("tree", "vm") if index % 2 == 0 else ("vm", "tree")
        for engine in engines:
            if engine in unavailable:
                continue
            environment = os.environ.copy()
            environment.pop("NIEVE_TEST_TREE", None)
            arguments = list(workload)
            if engine == "tree":
                if arguments[0] == "test":
                    environment["NIEVE_TEST_TREE"] = "1"
                else:
                    arguments.insert(1, "--tree")
            started = perf_counter()
            result = subprocess.run(
                [binary, *arguments],
                cwd=root,
                env=environment,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.PIPE,
                text=True,
                check=False,
            )
            if result.returncode == 0:
                samples[engine].append((perf_counter() - started) * 1000)
            else:
                print(f"{name},{engine},unavailable,{result.returncode},{result.stderr.strip()}", flush=True)
                unavailable.add(engine)
    for engine, times in samples.items():
        if times:
            print(f"{name},{engine},{len(times)},{median(times):.2f},{min(times):.2f},{max(times):.2f}", flush=True)
