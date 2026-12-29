import ctypes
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


def tree_cpu(scope):
    counters = dict(map(str.split, (scope / "cpu.stat").read_text().splitlines()))
    return dict(tree_usec=int(counters["usage_usec"]), tree_user_usec=int(counters["user_usec"]),
                tree_system_usec=int(counters["system_usec"]))


def snapshot(scope=None, launcher=None):
    proc = Path("/proc")
    tasks = {}
    child_ticks = {}
    for path in proc.glob("[0-9]*/stat"):
        try:
            _, fields = path.read_text(errors="replace").rsplit(")", 1)
        except (ProcessLookupError, FileNotFoundError):
            continue
        fields = fields.split()
        if launcher is not None and int(fields[1]) == launcher:
            child_ticks[path.parent.name] = list(map(int, fields[11:15]))
        tasks[(path.parent.name, fields[19])] = (
            int(fields[2]), int(fields[1]), int(fields[11]) + int(fields[12]))
    cpu = list(map(int, (proc / "stat").read_text().splitlines()[0].split()[1:9]))
    tree = tree_cpu(scope) if scope is not None else dict(tree_usec=0)
    memory = {k.rstrip(":"): int(v) for k, v, *_ in
              map(str.split, (proc / "meminfo").read_text().splitlines())}
    swap = {k: int(v) for k, v in map(str.split, (proc / "vmstat").read_text().splitlines())
            if k in ("pswpin", "pswpout")}
    pressure = {}
    for kind in ("cpu", "memory", "io"):
        for line in (proc / "pressure" / kind).read_text().splitlines():
            pressure[kind + "_" + line.split()[0]] = int(line.split("total=")[1])
    return dict(time=time.monotonic(), cpu=cpu, memory=memory, tasks=tasks,
                swap=swap, pressure=pressure, child_ticks=child_ticks, **tree)


def attribute_service(task):
    proc = Path("/proc") / str(task["pid"])
    try:
        group = (proc / "cgroup").read_text(errors="replace").strip()
        for unit in ("walinuxagent", "waagent", "cloud-final", "apt-daily",
                     "apt-daily-upgrade", "unattended-upgrades", "snapd"):
            if group == f"0::/system.slice/{unit}.service":
                stat = (proc / "stat").read_text(errors="replace")
                if stat.rsplit(")", 1)[1].split()[19] == str(task["start_tick"]):
                    task["service"] = unit
                return
    except (OSError, IndexError):
        return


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
    for task, (pgid, ppid, total) in end["tasks"].items():
        if pgid == group or task[0] == str(os.getpid()):
            continue
        delta = total - start["tasks"].get(task, (0, 0, 0))[2]
        if delta > 0:
            others.append((delta, (task, ppid)))
    mem = end["memory"]
    stats = dict(seconds=round(seconds, 3), busy_ticks=busy, total_ticks=sum(ticks),
                 busy=100 * busy / sum(ticks), iowait=100 * ticks[4] / sum(ticks),
                 steal=100 * ticks[7] / sum(ticks),
                 available_kib=mem["MemAvailable"], total_kib=mem["MemTotal"],
                 available_percent=100 * mem["MemAvailable"] / mem["MemTotal"],
                 swap_used_kib=mem["SwapTotal"] - mem["SwapFree"],
                 tree_usec=tree_usec, other_core_percent=external,
                 competing=max(abs(external), 100 * sum(t for t, _ in others) / hz / seconds),
                 top_other_ticks=[dict(ticks=t, pid=int(pid), ppid=ppid, start_tick=int(tick))
                                  for t, ((pid, tick), ppid) in sorted(others, reverse=True)[:5]])
    for key in ("tree_user_usec", "tree_system_usec"):
        if key in start or key in end:
            stats[key] = end[key] - start[key]
            if stats[key] < 0:
                raise ValueError("cgroup CPU counter reset")
    for k in ("pswpin", "pswpout"):
        stats[k] = end["swap"][k] - start["swap"][k]
    stats["swap_pages"] = stats["pswpin"] + stats["pswpout"]
    for k, value in end["pressure"].items():
        stats[k] = (value - start["pressure"][k]) / (seconds * 10000)
    stats["reasons"] = contention(stats, group is None)
    if stats["reasons"]:
        stats["uptime_seconds"] = time.clock_gettime(time.CLOCK_BOOTTIME)
        for task in stats["top_other_ticks"]:
            attribute_service(task)
    return {k: round(v, 5) if isinstance(v, float) else v for k, v in stats.items()}


def wait_for_idle(*, startup=False):
    required, attempts = (30, 60) if startup else (6, 18)
    os.sync()
    idle_streak = 0
    start = snapshot()
    for window in range(1, attempts + 1):
        time.sleep(10)
        end = snapshot()
        stats = interval(start, end, None)
        idle_streak = 0 if stats["reasons"] else idle_streak + 1
        print("before", encode(dict(stats, window=window, idle_streak=idle_streak)), flush=True)
        if idle_streak == required:
            return
        start = end
    raise SystemExit(f"runner not idle for {required} consecutive windows in {attempts} attempts")


def monitor(command, output):
    parent = next(line[3:] for line in Path("/proc/self/cgroup").read_text().splitlines()
                  if line.startswith("0::/"))
    scope = Path("/sys/fs/cgroup") / parent.lstrip("/") / f"type-{os.getpid()}"
    subprocess.run(["sudo", "-n", "mkdir", scope], check=True)
    try:
        return collect(command, output, scope)
    finally:
        subprocess.run(["sudo", "-n", "rmdir", scope], check=True)


def reap(output, command):
    pr_set_child_subreaper = 36
    if ctypes.CDLL(None, use_errno=True).prctl(pr_set_child_subreaper, 1, 0, 0, 0):
        raise OSError(ctypes.get_errno(), "cannot become child subreaper")
    with output.open("xb") as stream:
        print("ready", flush=True)
        if sys.stdin.readline() != "go\n":
            raise ValueError("missing start signal")
        start = time.process_time_ns()
        root = os.posix_spawnp(command[0], command, os.environ, file_actions=[
            (os.POSIX_SPAWN_DUP2, stream.fileno(), 1),
            (os.POSIX_SPAWN_OPEN, 0, os.devnull, os.O_RDONLY, 0),
            (os.POSIX_SPAWN_OPEN, 2, os.devnull, os.O_WRONLY, 0),
        ])
        status = None
        user = system = adopted = adopted_usec = 0
        while True:
            try:
                pid, code, usage = os.wait4(-1, 0)
            except ChildProcessError:
                break
            u = round(usage.ru_utime * 1_000_000)
            s = round(usage.ru_stime * 1_000_000)
            user += u
            system += s
            if pid == root:
                status = os.waitstatus_to_exitcode(code)
            else:
                adopted += 1
                adopted_usec += u + s
        if status is None:
            raise ValueError("missing Split wait status")
        print(encode(dict(exit=status, waited_usec=user + system, waited_user_usec=user,
                          waited_system_usec=system, adopted=adopted, adopted_usec=adopted_usec,
                          launcher_ns=time.process_time_ns() - start)), flush=True)
    os._exit(0)


def collect(command, output, scope):
    windows = []
    launch = ["bash", "-ec", 'sudo -n tee "$1/cgroup.procs" <<< "$$" >/dev/null; shift; exec "$@"',
              "type-session", scope, sys.executable, __file__, "--reap", output, *command]
    if any(tree_cpu(scope).values()):
        raise ValueError("benchmark cgroup already used")
    with subprocess.Popen(launch, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          start_new_session=True) as child:
        if child.stdout.readline() != b"ready\n":
            raise ValueError("subreaper failed to start")
        if (scope / "cgroup.procs").read_text().split() != [str(child.pid)]:
            raise ValueError("expected only the subreaper in the benchmark cgroup")
        first = start = snapshot(scope)
        child.stdin.write(b"go\n")
        child.stdin.close()
        while True:
            try:
                launcher_status = child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                launcher_status = None
            end = snapshot(scope, child.pid)
            window = interval(start, end, child.pid)
            windows.append(window)
            if launcher_status is not None:
                break
            window["launcher_children_ticks"] = end["child_ticks"]
            start = end
        if launcher_status:
            raise ValueError(f"subreaper failed: {launcher_status}")
        report = json.loads(child.stdout.read())
    if "populated 0" not in (scope / "cgroup.events").read_text().splitlines():
        raise ValueError("benchmark descendants still running")
    for i, window in enumerate(windows):
        print("during", i, encode(window))
    status = report["exit"]
    tree_usec = end["tree_usec"] - first["tree_usec"]
    tree_seconds = tree_usec / 1_000_000
    waited = report.get("waited_usec")
    valid = type(waited) is int and waited > 0
    residual = tree_usec - waited if valid else None
    busy_seconds = sum(w["busy_ticks"] for w in windows) / os.sysconf("SC_CLK_TCK")
    external = 100 * (busy_seconds - tree_seconds) / (end["time"] - first["time"])
    print("accounting", encode(dict(report, tree_seconds=tree_seconds, busy_seconds=busy_seconds,
                                    tree_start_usec=first["tree_usec"], tree_end_usec=end["tree_usec"],
                                    tree_user_usec=end["tree_user_usec"] - first["tree_user_usec"],
                                    tree_system_usec=end["tree_system_usec"] - first["tree_system_usec"],
                                    waited_seconds=waited / 1_000_000 if valid else None,
                                    residual_usec=residual, other_core_percent=external)),
          flush=True)
    if status:
        if output.stat().st_size:
            for failure in json.loads(output.read_bytes())["failures"]:
                print("failure", encode({k: failure[k] for k in ("workload", "phase", "round", "pass")
                                         if k in failure}))
        raise SystemExit("Split failed")
    return (tree_seconds > 0 and valid and abs(residual) <= 100_000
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
    print("waited_cpu wait4; launcher_children_ticks by PID: user, system, waited user, waited system")
    print("Unavailable: compiler-only CPU and RSS, hardware counters. Missing and null fields are unavailable.")
    print("All samples: production C, gilt identity from controls, source and answer hashes from workload by phase.")
    for label, rounds in (("warmup", 1), ("first", 5), ("second", 5)):
        print("session", label, time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), flush=True)
        raw = Path(os.environ["RUNNER_TEMP"]) / f"type-{label}.json"
        command = [sys.executable, "type_cost.py", "--compiler", compiler,
                   "--gilt-root", os.environ["GILT_ROOT"], "--rounds", str(rounds)]
        wait_for_idle(startup=label == "warmup")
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
    if sys.argv[1:2] == ["--reap"]:
        reap(Path(sys.argv[2]), sys.argv[3:])
    else:
        main()
