import json
import os
from pathlib import Path
import shutil
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]


class BrowserCases:
    def browser_command(self, *args, success=True, **extra):
        tools = self.work / "tools"
        if not tools.exists():
            tools.mkdir()
            node = subprocess.check_output(["node", "-p", "process.execPath"], text=True).strip()
            (tools / "node").symlink_to(node)
            (tools / "python3").symlink_to(sys.executable)
            solver = shutil.which(os.environ.get("GILT_Z3") or "z3")
            self.assertIsNotNone(solver, "browser policy checks require Z3")
            (tools / "z3").symlink_to(Path(solver).resolve())
        env = dict(PATH=str(tools), HOME=str(self.work), TMPDIR=str(self.work),
                   GILT_DRIVER=str(self.tool))
        env.update(extra)
        result = subprocess.run(args, cwd=self.work, env=env, text=True, capture_output=True, timeout=60)
        self.assertEqual(result.returncode == 0, success, result)
        return result

    def test_browser_byte_calls(self):
        source = self.work / "choose.vts"
        source.write_text("""
            export function bump(x: u8): u8 { return x === 255n ? x : x + 1n; }
            export function choose(x: u8, yes: boolean): u8 {
                return yes ? bump(x) : (x === 0n ? 0n : x - 1n);
            }
        """)
        compiler = ROOT / "scripts/gilt-web"
        self.trusted.write_text(json.dumps({
            "schema_version": 1, "semantics": "proof-pure-unsigned-v2", "functions": {
                "bump": dict(parameters=[["x", "u8"]], returns="u8", requires=[], ensures=[]),
                "choose": dict(parameters=[["x", "u8"], ["yes", "bool"]], returns="u8", requires=[], ensures=[]),
            }}))
        self.browser_command(compiler, "build", source, self.trusted, self.work / "choose.mjs")
        self.browser_command("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {choose} from './choose.mjs';
            for (let x = 0; x < 256; x++) {
                assert.equal(choose(x, true), Math.min(255, x+1));
                assert.equal(choose(x, false), Math.max(0, x-1));
            }
            for (const bad of [1n, -1, 0.1, 256, false, NaN]) assert.throws(() => choose(bad, true));
        """)

    def test_browser_scalar_views(self):
        compiler = ROOT / "scripts/gilt-web"
        baseline = ROOT / "examples/transfer.contracts.json"
        view = self.work / "views.gilt"
        view.write_text('view show = can_transfer text ["No", "Yes"];\n'
                        'string join = concat; string part = slice; string same = equal;\n'
                        'json page = { results: list(1, { title: string(2) }) };')
        self.browser_command(compiler, "build", ROOT / "examples/transfer.gilt", "--baseline",
                             baseline, "--view", view, "--target", "web", "--out", self.out)
        self.browser_command("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {show, join, part, same, page} from './app/program.mjs';
            const target = {};
            assert.equal(show(target, 42n, 0n, 42n, true), true);
            assert.equal(target.textContent, 'Yes');
            assert.equal(show(target, 42n, 0n, 43n, true), false);
            assert.equal(target.textContent, 'No');
            assert.equal(part(join('a', '🚉b'), 1n, 2n), '🚉');
            assert.equal(same('aa', 'ab'), false);
            assert.throws(() => part('aa', 0, 1), TypeError);
            assert.throws(() => page('{"results":[{"title":"abc"}]}'), TypeError);
        """)

    def test_browser_demo(self):
        demo = ("python3", ROOT / "scripts/browser_search_demo.py", "--out", self.out)
        self.browser_command(*demo, success=False, GILT_DRIVER=str(self.work / "absent"))
        self.assertFalse(self.out.exists())
        self.browser_command(*demo)
        self.assertIn("six arrival orders", (self.out / "checks.txt").read_text())
        html = (self.out / "prototype.html").read_text()
        self.assertNotIn("from './", html)
        self.assertIn("function createSearch", html)

    def test_browser_views(self):
        compiler = ROOT / "scripts/gilt-web"
        reading = ROOT / "examples/reading"
        baseline = reading / "policy.contracts.json"
        source = reading / "policy.gilt"
        view = self.work / "view.gilt"
        view.write_bytes((reading / "records.gilt").read_bytes())
        self.browser_command(compiler, "baseline", source, "--view", view, "--out", self.trusted)
        self.assertEqual(json.loads(self.trusted.read_bytes()), json.loads(baseline.read_bytes()))
        build = (compiler, "build", source, "--baseline", baseline, "--view", view,
                 "--target", "web", "--out", self.out)
        for edit in ["view x = { q: input prevent };", "view x = { q: text, q: disabled };",
                     "view x = { q: click allow, t: text };", "view x = { q: list(reading, label) };",
                     "view x = { q: innerHTML };", "view x = accepts hidden; garbage"]:
            view.write_text((reading / "records.gilt").read_text() + edit)
            self.browser_command(*build, success=False)
            self.assertFalse(self.out.exists())
        view.write_text((reading / "records.gilt").read_text().replace("string(32)", "string(33)"))
        self.browser_command(*build, success=False)
        self.assertFalse(self.out.exists())
        view.write_bytes((reading / "records.gilt").read_bytes())
        self.browser_command(*build)
        shutil.copy(reading / "browser.mjs", self.out)
        self.browser_command("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {makeReport} from './app/browser.mjs';
            const bytes = text => new TextEncoder().encode(text);
            const config = bytes('{"limit":"42"}');
            assert.equal(makeReport(config, bytes('{"label":"east","value":"42"}')),
                         '{"accepted":true,"label":"east","value":"42"}');
            assert.equal(makeReport(config, bytes('{"label":"east","value":"18446744073709551615"}')),
                         '{"accepted":false,"label":"east","value":"18446744073709551615"}');
            assert.throws(() => makeReport(config, Uint8Array.of(255)), TypeError);
        """)

    def test_browser_offline(self):
        for path in ["scripts/gilt-web", "scripts/browser_policy.py", "scripts/browser_views.py",
                     "src/web/events.js", "src/web/form.js", "src/web/json.js", "src/web/string.js"]:
            destination = self.work / path
            destination.parent.mkdir(exist_ok=True, parents=True)
            shutil.copy(ROOT / path, destination)
        example = self.work / "examples/browser-search"
        shutil.copytree(ROOT / "examples/browser-search", example)
        offline = example / "offline"
        build = ("python3", offline / "build.py", self.out)
        self.browser_command(*build, success=False, GILT_DRIVER=str(self.work / "absent"))
        self.assertFalse(self.out.exists())
        self.browser_command(*build)
        self.browser_command("node", offline / "check-paired.mjs", self.out)
        shutil.copy(ROOT / "tests/search-lifecycle.mjs", self.out)
        self.browser_command("node", self.out / "search-lifecycle.mjs")
        self.browser_command("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {count, canSearch, decodePage} from './app/app/program.mjs';
            assert.equal(count('🚉駅'), 2n);
            assert.equal(canSearch(0n), false);
            assert.equal(canSearch(1n), true);
            assert.throws(() => decodePage('{"results":[],"results":[]}'), TypeError);
            assert.throws(() => decodePage('{"results":[{"title":"X","id":"01"}]}'), TypeError);
        """)
        self.browser_command(*build, success=False)
        self.browser_command("node", self.out / "search-lifecycle.mjs")

    def test_browser_record_gate(self):
        compiler = ROOT / "scripts/gilt-web"
        example = ROOT / "examples/browser-search"
        for policy, module in [("transitions", "policy"), ("pair", "pair")]:
            source = example / f"{policy}.vts"
            baseline = example / f"{policy}.contracts.json"
            draft = self.browser_command(compiler, "baseline", source)
            self.assertEqual(json.loads(draft.stdout), json.loads(baseline.read_text()))
            proof = self.browser_command(compiler, "build", source, baseline, self.work / f"{module}.mjs")
            self.assertEqual(json.loads(proof.stdout)["status"], "passed")
        for name in ("controller", "pair-controller", "check", "check-pair"):
            shutil.copy(example / f"{name}.mjs", self.work)
        for name in ("check", "check-pair"):
            self.browser_command("node", f"{name}.mjs")
        original = (example / "transitions.vts").read_text()
        source = self.work / "bad.vts"
        for before, after in [
                ("accepted: state.active && ticket === state.epoch", "accepted: state.active"),
                ("return { epoch:", "const unsafe = state.epoch + 1n; return { epoch:"),
                ("ensures(result.active === false);", "ensures(true);"),
                ("epoch: state.epoch,", "epoch: state__epoch,")]:
            source.write_text(original.replace(before, after))
            result = self.browser_command(compiler, "build", source, example / "transitions.contracts.json",
                                          self.out, success=False)
            if after.startswith(("accepted", "const")):
                report = json.loads(result.stdout)
                self.assertTrue(any(d.get("counterexample") for d in report["diagnostics"]))
            self.assertFalse(self.out.exists())

    def test_browser_scalar_gate(self):
        compiler = ROOT / "scripts/gilt-web"
        example = ROOT / "examples/browser-search"
        source = self.work / "policy.vts"
        original = (example / source.name).read_text()
        source.write_text(original)
        trusted = example / "policy.contracts.json"
        draft = self.browser_command(compiler, "baseline", source)
        self.assertEqual(json.loads(draft.stdout), json.loads(trusted.read_text()))
        self.out = self.work / "policy.mjs"
        build = (compiler, "build", source, trusted, self.out)
        for edit in ["epoch", "epoch + 1", "epoch / 1n", "eval(epoch)"]:
            source.write_text(original.replace("return epoch + 1n;", f"return {edit};"))
            failed = self.browser_command(*build, success=False)
            if edit == "epoch":
                proof = json.loads(failed.stdout)
                self.assertEqual(proof["status"], "failed")
                self.assertIn("epoch", proof["diagnostics"][0]["counterexample"])
            self.assertFalse(self.out.exists())
        source.write_text(original)
        self.browser_command(*build)
        before = self.out.read_bytes()
        self.browser_command(*build, success=False)
        self.assertEqual(self.out.read_bytes(), before)
        self.browser_command("node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {nextEpoch, canPublish} from './policy.mjs';
            assert.equal(nextEpoch(18446744073709551614n), 18446744073709551615n);
            assert.throws(() => nextEpoch(18446744073709551615n));
            assert.throws(() => nextEpoch(1));
            assert.equal(canPublish(2n, 1n, true), false);
        """)
