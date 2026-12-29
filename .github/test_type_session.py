import io
import json
import sys
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import call, patch

import type_cost as split
import type_session
from type_session import contention, interval, receipt, validate


class Preflight(unittest.TestCase):
    def snapshots(self, noisy):
        pressure = 0
        for i in range(19):
            if i in noisy:
                pressure += 280618
            yield dict(time=i * 10, cpu=[0, 0, 0, i * 4000, 0, 0, 0, 0],
                       tasks={}, tree_usec=0, swap=dict(pswpin=0, pswpout=0),
                       memory=dict(MemAvailable=900, MemTotal=1000, SwapTotal=0, SwapFree=0),
                       pressure=dict(cpu_some=0, io_some=pressure, memory_some=0))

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
                           tasks={("12345678", "0"): (42, "gilt", 8 * hz),
                                  ("12345679", "0"): (43, "other", hz)})
        stats = interval(start, end, 42)
        self.assertEqual(stats["reasons"], ["competing"])
        self.assertEqual(stats["top_other_ticks"], [(hz, "other")])
        self.assertEqual(stats["competing"], 10)


if __name__ == "__main__":
    raw = Path(sys.argv.pop())
    unittest.main()
