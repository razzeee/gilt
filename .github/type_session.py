import hashlib
import itertools
import json
import os
from pathlib import Path
import subprocess
import sys
import time

import type_cost as split


WORKLOADS = "9c24461693c3ed49ba963574caaf17a214ac87f7c2484ed630127fa9b9a42170"
LIMITS = dict(cpu_some=2, memory_some=0.1, io_some=1, steal=0, iowait=1,
              swap_pages=0, competing=5)


def contention(stats, before):
    limits = LIMITS | ({"busy": 5} if before else {})
    reasons = [key for key, limit in limits.items() if stats[key] > limit]
    if any(stats[key] < 0 for key in limits):
        reasons.append("counter_reset")
    if stats["available_percent"] < 20:
        reasons.append("available_percent")
    return reasons


def snapshot(scope=None):
    proc = Path("/proc")
    tasks = {}
    for path in proc.glob("[0-9]*/stat"):
        try:
            name, fields = path.read_text(errors="replace").rsplit(")", 1)
        except (ProcessLookupError, FileNotFoundError):
            continue
        fields = fields.split()
        tasks[(path.parent.name, fields[19])] = (
            int(fields[2]), name.split("(", 1)[1], int(fields[11]) + int(fields[12]))
    cpu = list(map(int, (proc / "stat").read_text().splitlines()[0].split()[1:9]))
    tree_usec = 0
    if scope is not None:
        counters = dict(map(str.split, (scope / "cpu.stat").read_text().splitlines()))
        tree_usec = int(counters["usage_usec"])
    memory = {k.rstrip(":"): int(v) for k, v, *_ in
              map(str.split, (proc / "meminfo").read_text().splitlines())}
    swap = {k: int(v) for k, v in map(str.split, (proc / "vmstat").read_text().splitlines())
            if k in ("pswpin", "pswpout")}
    pressure = {}
    for kind in ("cpu", "memory", "io"):
        for line in (proc / "pressure" / kind).read_text().splitlines():
            pressure[kind + "_" + line.split()[0]] = int(line.split("total=")[1])
    return dict(time=time.monotonic(), cpu=cpu, memory=memory, tasks=tasks,
                swap=swap, pressure=pressure, times=os.times(), tree_usec=tree_usec)


def interval(start, end, group):
    seconds = end["time"] - start["time"]
    if (seconds <= 0 or len(start["cpu"]) != 8 or len(end["cpu"]) != 8
            or start["pressure"].keys() != end["pressure"].keys()):
        raise ValueError("incomplete telemetry window")
    ticks = [b - a for a, b in zip(start["cpu"], end["cpu"])]
    busy = sum(ticks) - ticks[3] - ticks[4] - ticks[7]
    hz = os.sysconf("SC_CLK_TCK")
    tree_usec = end["tree_usec"] - start["tree_usec"]
    if (min(ticks) < 0 or not sum(ticks) or tree_usec < 0
            or any(end[k][name] < start[k][name]
                   for k in ("pressure", "swap") for name in start[k])):
        raise ValueError("counter reset or stalled host clock")
    external = 100 * (busy / hz - tree_usec / 1_000_000) / seconds
    others = []
    for task, (pgid, name, total) in end["tasks"].items():
        if pgid == group or task[0] == str(os.getpid()):
            continue
        delta = total - start["tasks"].get(task, (0, "", 0))[2]
        if delta > 0:
            others.append((delta, name))
    mem = end["memory"]
    stats = dict(seconds=round(seconds, 3), busy_ticks=busy, total_ticks=sum(ticks),
                 busy=100 * busy / sum(ticks), iowait=100 * ticks[4] / sum(ticks),
                 steal=100 * ticks[7] / sum(ticks),
                 available_kib=mem["MemAvailable"], total_kib=mem["MemTotal"],
                 available_percent=100 * mem["MemAvailable"] / mem["MemTotal"],
                 swap_used_kib=mem["SwapTotal"] - mem["SwapFree"],
                 tree_usec=tree_usec, other_core_percent=external,
                 competing=max(abs(external), 100 * sum(t for t, _ in others) / hz / seconds),
                 top_other_ticks=sorted(others, reverse=True)[:5])
    for k in ("pswpin", "pswpout"):
        stats[k] = end["swap"][k] - start["swap"][k]
    stats["swap_pages"] = stats["pswpin"] + stats["pswpout"]
    for k, value in end["pressure"].items():
        stats[k] = (value - start["pressure"][k]) / (seconds * 10000)
    stats["reasons"] = contention(stats, group is None)
    return {k: round(v, 5) if isinstance(v, float) else v for k, v in stats.items()}


def wait_for_idle():
    os.sync()
    idle_streak = 0
    start = snapshot()
    for window in range(1, 19):
        time.sleep(10)
        end = snapshot()
        stats = interval(start, end, None)
        idle_streak = 0 if stats["reasons"] else idle_streak + 1
        print("before", encode(dict(stats, window=window, idle_streak=idle_streak)), flush=True)
        if idle_streak == 6:
            return
        start = end
    raise SystemExit("runner not idle for six consecutive windows in 18 attempts")


def monitor(command, output):
    wait_for_idle()
    parent = next(line[3:] for line in Path("/proc/self/cgroup").read_text().splitlines()
                  if line.startswith("0::/"))
    scope = Path("/sys/fs/cgroup") / parent.lstrip("/") / f"type-{os.getpid()}"
    subprocess.run(["sudo", "-n", "mkdir", scope], check=True)
    try:
        return collect(command, output, scope)
    finally:
        subprocess.run(["sudo", "-n", "rmdir", scope], check=True)


def collect(command, output, scope):
    windows = []
    launch = ["bash", "-ec", 'sudo -n tee "$1/cgroup.procs" <<< "$$" >/dev/null; shift; exec "$@"',
              "type-session", scope, *command]
    first = start = snapshot(scope)
    if first["tree_usec"]:
        raise ValueError("benchmark cgroup already used")
    with output.open("xb") as stream, subprocess.Popen(
            launch, stdout=stream, stderr=subprocess.DEVNULL, start_new_session=True) as child:
        while True:
            try:
                status = child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                status = None
            end = snapshot(scope)
            windows.append(interval(start, end, child.pid))
            if status is not None:
                break
            start = end
    if "populated 0" not in (scope / "cgroup.events").read_text().splitlines():
        raise ValueError("benchmark descendants still running")
    for i, window in enumerate(windows):
        print("during", i, encode(window))
    tree_seconds = end["tree_usec"] / 1_000_000
    waited = sum(end["times"][2:4]) - sum(first["times"][2:4])
    busy_seconds = sum(w["busy_ticks"] for w in windows) / os.sysconf("SC_CLK_TCK")
    external = 100 * (busy_seconds - tree_seconds) / (end["time"] - first["time"])
    print("accounting", encode(dict(tree_seconds=tree_seconds, busy_seconds=busy_seconds,
                                    waited_seconds=waited, other_core_percent=external, exit=status)),
          flush=True)
    if status:
        if output.stat().st_size:
            for failure in json.loads(output.read_bytes())["failures"]:
                print("failure", encode({k: failure[k] for k in ("workload", "phase", "round", "pass")
                                         if k in failure}))
        raise SystemExit("Split failed")
    return (tree_seconds > 0 and abs(waited - tree_seconds) <= 0.1
            and abs(external) <= LIMITS["competing"] and not any(w["reasons"] for w in windows))


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)


def validate(data, rounds, compiler):
    if (data["failures"] or data["protocol"] != "type-cost-v1"
            or data["rounds"] != rounds or data["warmup_rounds"] != 1
            or data["native_cache_bytes"] != 67108864
            or data["tools"]["gilt"]["sha256"] != compiler
            or hashlib.sha256(encode(data["workloads"]).encode()).hexdigest() != WORKLOADS):
        raise ValueError("invalid session controls")
    pending = set(itertools.product(data["workloads"], ("timed", "profile"),
                                    split.PHASES, range(1, rounds + 1)))
    flags = set()
    for row in data["samples"]:
        name, phase = row["workload"], row["phase"]
        key = name, row["pass"], phase, row["round"]
        if key not in pending:
            raise ValueError("duplicate or unexpected sample")
        pending.remove(key)
        case = data["workloads"][name]
        edit = phase == "edit"
        if (row["compiler_sha256"] != compiler or row["backend"] != "c"
                or row["compiler"] != "production"
                or row["compiler_identity"] != data["tools"]["gilt"]["version"]
                or row["source_sha256"] != case["edit_sha256" if edit else "clean_sha256"]
                or row["output_sha256"] != case["edited_sha256" if edit else "original_sha256"]):
            raise ValueError(f"invalid sample identity: {key}")
        if row["pass"] == "timed":
            required = [row.get(k) for k in split.TIMED]
            if name != "full-string":
                required.extend(row.get(k) for k in ("cache_bytes", "retained_disk_bytes"))
        else:
            required = [row["solver"].get(k) for k in split.PROFILE]
            required.extend(row.get(k) for k in ("solver_ns", "solver_queries",
                                                 "temporary_peak_sampled_bytes"))
        if any(type(value) not in (int, float) or value < 0 for value in required):
            raise ValueError(f"invalid sample metrics: {key}")
        if name == "full-string" and row["pass"] == "profile":
            alloc = row["allocations"]
            if alloc["iterations"] != 1000 or alloc["retained_bytes"] != 0:
                raise ValueError("invalid string release")
            if alloc["peak_bytes"] > 36:
                flags.add((name, phase, "profile", "peak_bytes"))
    if pending:
        raise ValueError("incomplete sample grid")
    expected = split.comparisons([split.integer(t) for t in split.WIDTHS], data["samples"], rounds)
    if data["comparisons"] != expected:
        raise ValueError("comparisons do not match samples")
    for name, phases in expected.items():
        for phase, modes in phases.items():
            for mode, metrics in modes.items():
                for metric, result in metrics.items():
                    if result["breach"]:
                        flags.add((name, phase, mode, metric))
    return sorted(flags)


def receipt(data, raw):
    sections = ("workloads", "samples", "comparisons")
    yield "controls " + encode({k: v for k, v in data.items() if k not in sections})
    hashes = {k: hashlib.sha256(encode(data[k]).encode()).hexdigest() for k in sections}
    yield "sha256 " + encode(dict(hashes, raw=hashlib.sha256(raw.read_bytes()).hexdigest()))
    for name, workload in data["workloads"].items():
        yield "workload " + encode([name, workload])
    common = {"compiler", "compiler_identity", "compiler_sha256", "backend",
              "source_sha256", "output_sha256"}
    for row in data["samples"]:
        yield "sample " + encode({k: v for k, v in row.items() if k not in common})
    for name, phases in data["comparisons"].items():
        for phase, modes in phases.items():
            for mode, metrics in modes.items():
                yield "comparison " + encode([name, phase, mode, metrics])


def main():
    compiler = Path(os.environ["GILT_TYPE_COMPILER"])
    tools = split.tools(compiler)
    print("idle_limits", encode(dict(LIMITS, before_busy=5, min_available_percent=20,
                                    max_abs_other_core_percent=5)))
    print("Percent units: PSI wall time, busy/iowait/steal host capacity, competing one core.")
    print("ticks_per_second", os.sysconf("SC_CLK_TCK"), "logical_cpus", os.cpu_count(),
          "tree_cpu", "cgroup_v2_usage_usec", "max_waited_difference_seconds", 0.1)
    print("Unavailable: compiler-only CPU and RSS, hardware counters. Missing and null fields are unavailable.")
    print("All samples: production C, gilt identity from controls, source and answer hashes from workload by phase.")
    for label, rounds in (("warmup", 1), ("first", 5), ("second", 5)):
        print("session", label, time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), flush=True)
        raw = Path(os.environ["RUNNER_TEMP"]) / f"type-{label}.json"
        command = [sys.executable, "type_cost.py", "--compiler", compiler,
                   "--gilt-root", os.environ["GILT_ROOT"], "--rounds", str(rounds)]
        idle = monitor(command, raw)
        data = json.loads(raw.read_bytes())
        if data["tools"] != tools:
            raise SystemExit("tool identity changed between sessions")
        flags = validate(data, rounds, tools["gilt"]["sha256"])
        for line in receipt(data, raw):
            print(line)
        print("session_end", label, "idle_screen_passed", idle, "flags", len(flags))
        if not idle:
            raise SystemExit("contended session: descriptive only")
        if rounds == 5 and not flags:
            break
    print("Review telemetry and investigate any repeated flags before drawing conclusions.")


if __name__ == "__main__":
    main()
