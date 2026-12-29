import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import call, patch

import type_cost as split
import type_session
from type_session import contention, interval, receipt, validate


class Launcher(unittest.TestCase):
    def test_waits_for_orphan_even_after_failure(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "output"
            command = [sys.executable, "-c", """
import os
if os.fork():
    os._exit(7)
os.setsid()
print("orphan")
"""]
            result = subprocess.run(
                [sys.executable, type_session.__file__, "--reap", output, *command],
                input=b"go\n", capture_output=True, timeout=5)
            self.assertEqual(result.returncode, 0, result.stderr)
            ready, report = result.stdout.splitlines()
            self.assertEqual(ready, b"ready")
            data = json.loads(report)
            self.assertEqual(data["exit"], 7)
            self.assertEqual(data["adopted"], 1)
            self.assertGreater(data["waited_usec"], 0)
            self.assertEqual(output.read_text(), "orphan\n")


class Preflight(unittest.TestCase):
    def test_failed_window_only_attributes_known_services_for_same_process(self):
        first, last = list(self.snapshots({1}))[:2]
        last["tasks"] = {("12345679", "567"): (43, 123, 1)}
        for unit, tick, expected in (("walinuxagent", 567, "walinuxagent"),
                                     ("walinuxagent", 568, None), ("private", 567, None)):
            stat = f"12345679 (private) S 123 43 " + "0 " * 16 + str(tick)
            with self.subTest(unit=unit, tick=tick), patch.object(Path, "read_text", side_effect=[
                    f"0::/system.slice/{unit}.service\n", stat]):
                stats = interval(first, last, None)
            self.assertEqual(stats["top_other_ticks"][0].get("service"), expected)
            self.assertNotIn("private", json.dumps(stats))

    def test_window_reports_cpu_split_and_rejects_component_resets(self):
        first, last = list(self.snapshots(set()))[:2]
        first.update(tree_user_usec=10, tree_system_usec=10, tree_usec=20)
        last.update(tree_user_usec=30, tree_system_usec=15, tree_usec=45)
        stats = interval(first, last, 42)
        self.assertEqual(stats["tree_user_usec"], 20)
        self.assertEqual(stats["tree_system_usec"], 5)
        for key in ("tree_user_usec", "tree_system_usec"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                interval(first, last | {key: 9}, 42)

    def test_cumulative_difference_uses_only_cpu_after_ready(self):
        hz = os.sysconf("SC_CLK_TCK")
        for waited, accepted in ((900000, True), (899999, False), (1100001, False),
                                 (0, False), (None, False)):
            with self.subTest(waited=waited), tempfile.TemporaryDirectory() as directory:
                scope = Path(directory)
                (scope / "cgroup.events").write_text("populated 0\n")
                (scope / "cpu.stat").write_text("usage_usec 0\nuser_usec 0\nsystem_usec 0\n")
                (scope / "cgroup.procs").write_text("42\n")
                first, last = list(self.snapshots(set()))[:2]
                first.update(tree_usec=200000, tree_user_usec=200000, tree_system_usec=0)
                last.update(tree_usec=1200000, tree_user_usec=1200000, tree_system_usec=0)
                last["cpu"][0] = hz
                report = dict(exit=0, waited_usec=waited, waited_user_usec=waited,
                              waited_system_usec=0, adopted=0, adopted_usec=0, launcher_ns=1000)
                with patch("type_session.snapshot", side_effect=[first, last]), \
                        patch("subprocess.Popen") as launch, redirect_stdout(io.StringIO()):
                    child = launch.return_value.__enter__.return_value
                    child.pid = 42
                    child.stdout.readline.return_value = b"ready\n"
                    child.stdout.read.return_value = json.dumps(report).encode()
                    child.wait.return_value = 0
                    self.assertEqual(type_session.collect(["unused"], scope / "out", scope),
                                     accepted)

    def snapshots(self, noisy, kind="io_some"):
        pressure = 0
        for i in range(61):
            if i in noisy:
                pressure += 280618
            yield dict(time=i * 10, cpu=[0, 0, 0, i * 4000, 0, 0, 0, 0],
                       tasks={}, tree_usec=0, swap=dict(pswpin=0, pswpout=0),
                       memory=dict(MemAvailable=900, MemTotal=1000, SwapTotal=0, SwapFree=0),
                       pressure=dict(cpu_some=0, io_some=0, memory_some=0) | {kind: pressure})

    def test_startup_pressure_at_four_minutes_restarts_five_minute_wait(self):
        with patch("os.sync"), patch("time.sleep") as sleep, \
                patch("type_session.snapshot", side_effect=self.snapshots({24}, "cpu_some")), \
                redirect_stdout(io.StringIO()) as log:
            type_session.wait_for_idle(startup=True)
        self.assertEqual(sleep.call_args_list, [call(10)] * 54)
        rows = [json.loads(line.removeprefix("before ")) for line in log.getvalue().splitlines()]
        self.assertEqual([r["window"] for r in rows], list(range(1, 55)))
        self.assertEqual(rows[23]["reasons"], ["cpu_some"])
        self.assertEqual([r["idle_streak"] for r in rows], [*range(1, 24), *range(31)])

    def test_startup_exhausts_after_sixty_windows(self):
        with patch("os.sync"), patch("time.sleep") as sleep, \
                patch("type_session.snapshot", side_effect=self.snapshots({24, 31}, "cpu_some")), \
                redirect_stdout(io.StringIO()) as log:
            with self.assertRaisesRegex(SystemExit, "runner not idle"):
                type_session.wait_for_idle(startup=True)
        self.assertEqual(sleep.call_args_list, [call(10)] * 60)
        rows = log.getvalue().splitlines()
        self.assertEqual(len(rows), 60)
        self.assertEqual(json.loads(rows[-1].removeprefix("before "))["idle_streak"], 29)

    def test_only_warmup_needs_thirty_idle_windows(self):
        tools = {"gilt": {"sha256": "test"}}
        starts = []

        def monitor(command, path):
            starts.append((path.name, sleep.call_count))
            return True

        with patch.dict(os.environ, GILT_TYPE_COMPILER="gilt", GILT_ROOT=".", RUNNER_TEMP="."), \
                patch.object(split, "tools", return_value=tools), \
                patch("os.sync"), patch("time.sleep") as sleep, \
                patch("type_session.snapshot", side_effect=self.snapshots(set())), \
                patch("type_session.monitor", monitor), \
                patch.object(Path, "read_bytes", return_value=json.dumps(dict(tools=tools)).encode()), \
                patch("type_session.validate", return_value=["flag"]), \
                patch("type_session.receipt", return_value=[]), redirect_stdout(io.StringIO()):
            type_session.main()
        self.assertEqual(starts, [("type-warmup.json", 30), ("type-first.json", 36),
                                  ("type-second.json", 42)])

    def test_requires_six_new_idle_windows_after_io_pressure(self):
        with patch("os.sync") as sync, patch("time.sleep") as sleep, \
                patch("type_session.snapshot", side_effect=self.snapshots({6})), \
                redirect_stdout(io.StringIO()) as log:
            type_session.wait_for_idle()
        sync.assert_called_once_with()
        self.assertEqual(sleep.call_args_list, [call(10)] * 12)
        rows = [json.loads(line.removeprefix("before ")) for line in log.getvalue().splitlines()]
        self.assertEqual([r["idle_streak"] for r in rows], [1, 2, 3, 4, 5, 0, 1, 2, 3, 4, 5, 6])
        self.assertEqual(rows[5]["reasons"], ["io_some"])

    def test_exhaustion_with_five_idle_windows_at_the_deadline(self):
        with patch("os.sync"), patch("time.sleep") as sleep, \
                patch("type_session.snapshot", side_effect=self.snapshots({1, 7, 13})), \
                redirect_stdout(io.StringIO()) as log:
            with self.assertRaisesRegex(SystemExit, "runner not idle"):
                type_session.wait_for_idle()
        self.assertEqual(sleep.call_args_list, [call(10)] * 18)
        self.assertEqual(len(log.getvalue().splitlines()), 18)


class Receipt(unittest.TestCase):
    def test_receipt(self):
        data = json.loads(raw.read_bytes())
        lines = list(receipt(data, raw))
        self.assertLess(max(map(len, lines)), 1500)
        self.assertEqual(sum(line.startswith("sample ") for line in lines), 570)
        self.assertEqual(sum(line.startswith("comparison ") for line in lines), 42)
        self.assertNotIn(str(raw.parent.resolve()), "".join(lines))
        self.assertIn("functions_reused", "".join(lines))

    def test_complete_session(self):
        data = json.loads(raw.read_bytes())
        compiler = data["tools"]["gilt"]["sha256"]
        validate(data, 5, compiler)
        for field in ("output_sha256", "compiler_sha256", "source_sha256"):
            with self.subTest(field=field), self.assertRaises(ValueError):
                validate(data | {
                    "samples": [data["samples"][0] | {field: "wrong"}, *data["samples"][1:]]
                }, 5, compiler)
        with self.assertRaises(ValueError):
            validate(data | {"failures": [{}]}, 5, compiler)
        with self.assertRaises(ValueError):
            validate(data | {"samples": data["samples"][:-1]}, 5, compiler)
        with self.assertRaises(ValueError):
            validate(data | {"comparisons": {}}, 5, compiler)
        for sample in data["samples"]:
            if sample["workload"] == "shared-i8" and sample["pass"] == "timed":
                sample["execution_ns"] = 10**12
        cases = [split.integer(t) for t in split.WIDTHS]
        data["comparisons"] = split.comparisons(cases, data["samples"], 5)
        self.assertIn(("shared-i8", "edit", "timed", "execution_ns"), validate(data, 5, compiler))
        data["samples"][-1]["allocations"]["retained_bytes"] = 1
        with self.assertRaises(ValueError):
            validate(data, 5, compiler)

    def test_requires_metrics_outside_shared_comparisons(self):
        data = json.loads(raw.read_bytes())
        compiler = data["tools"]["gilt"]["sha256"]
        rows = {r["pass"]: r for r in data["samples"] if r["workload"] == "full-string"}
        for metrics, key in ((rows["timed"], "execution_ns"),
                             (rows["profile"]["solver"], "cpu_seconds"),
                             (rows["profile"], "solver_queries")):
            original = metrics[key]
            metrics[key] = None
            with self.subTest(key=key), self.assertRaises(ValueError):
                validate(data, 5, compiler)
            metrics[key] = original

    def test_idle_limits(self):
        quiet = dict(cpu_some=0, memory_some=0, io_some=0, steal=0, iowait=0,
                     swap_pages=0, competing=0, busy=99, available_percent=50)
        self.assertFalse(contention(quiet, before=False))
        self.assertTrue(contention(quiet, before=True))
        for key in quiet.keys() - {"busy"}:
            with self.subTest(key=key):
                noisy = quiet | {key: 0 if key == "available_percent" else 10}
                self.assertTrue(contention(noisy, before=False))

    def test_exited_competitor_in_one_window(self):
        import os
        hz = os.sysconf("SC_CLK_TCK")
        start = dict(time=0, cpu=[0] * 8, tasks={}, swap=dict(pswpin=0, pswpout=0),
                     pressure=dict(cpu_some=0, io_some=0, memory_some=0), tree_usec=0)
        end = start | dict(time=10, cpu=[12 * hz, 0, 0, 8 * hz, 0, 0, 0, 0],
                           memory=dict(MemAvailable=900, MemTotal=1000, SwapTotal=0, SwapFree=0),
                           tree_usec=8_000_000)
        stats = interval(start, end, 42)
        self.assertEqual(stats["competing"], 40)
        self.assertEqual(stats["reasons"], ["competing"])
        self.assertFalse(interval(start, end | dict(tree_usec=12_000_000), 42)["reasons"])

    def test_counters_must_be_complete_and_monotonic(self):
        start = dict(time=0, cpu=[100] * 8, tasks={}, tree_usec=100,
                     swap=dict(pswpin=1, pswpout=0),
                     pressure=dict(cpu_some=1, io_some=0, memory_some=0))
        end = start | dict(time=10, cpu=[100, 100, 100, 1100, 100, 100, 100, 100],
                           memory=dict(MemAvailable=900, MemTotal=1000, SwapTotal=0, SwapFree=0))
        for change in (dict(tree_usec=99), dict(cpu=end["cpu"][:-1]),
                       dict(cpu=[99, 101, *end["cpu"][2:]]),
                       dict(swap=dict(pswpin=0, pswpout=1)),
                       dict(pressure=start["pressure"] | {"cpu_some": 0})):
            with self.subTest(change=change), self.assertRaises(ValueError):
                interval(start, end | change, 42)
        for key in ("tree_usec", "pressure", "swap", "cpu"):
            with self.subTest(key=key), self.assertRaises(KeyError):
                interval(start, {k: v for k, v in end.items() if k != key}, 42)

    def test_external_cpu_excludes_the_collector_group(self):
        import os
        hz = os.sysconf("SC_CLK_TCK")
        start = dict(time=0, cpu=[0] * 8, tasks={}, tree_usec=0, swap=dict(pswpin=0, pswpout=0),
                     pressure=dict(cpu_some=0, io_some=0, memory_some=0))
        end = start | dict(time=10, cpu=[9 * hz, 0, 0, 11 * hz, 0, 0, 0, 0], tree_usec=8_000_000,
                           memory=dict(MemAvailable=900, MemTotal=1000, SwapTotal=0, SwapFree=0),
                           tasks={("12345678", "0"): (42, 1, 8 * hz),
                                  ("12345679", "567"): (43, 123, hz)})
        with patch("time.clock_gettime", return_value=345.5), \
                patch.object(Path, "read_text", return_value="0::/system.slice/private.service\n"):
            stats = interval(start, end, 42)
        self.assertEqual(stats["reasons"], ["competing"])
        self.assertEqual(stats["uptime_seconds"], 345.5)
        self.assertEqual(stats["top_other_ticks"], [dict(ticks=hz, pid=12345679, ppid=123,
                                                         start_tick=567)])
        self.assertNotIn("private", json.dumps(stats))
        self.assertEqual(stats["competing"], 10)


if __name__ == "__main__":
    raw = Path(sys.argv.pop())
    unittest.main()
