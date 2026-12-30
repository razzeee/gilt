import hashlib
import json
import os
import subprocess

from scripts import installed_builds


class PackageRelease:
    def release_project(self):
        project = self.work / "project"
        store = self.work / "store"
        (project / "src").mkdir(parents=True)
        (store / "shop").mkdir(parents=True)
        for file, text in installed_builds.PROJECT.items():
            (project / file).write_text(text)
        self.manifest = project / "gilt.json"
        data = json.loads(self.manifest.read_text())
        data["package"] = {"name": "shop", "version": "1.0.0",
                           "exports": [{"module": "main", "symbols": ["identity"]}]}
        self.manifest.write_text(json.dumps(data))
        self.history = store / "shop/history.json"
        self.history.write_text(json.dumps({"schema_version": 1, "name": "shop", "releases": []}))
        self.command = (self.tool, "package", "baseline", project, "--store", store)
        return project / "src/main.gilt"

    def inspect_release(self, status=0, **kwargs):
        result = subprocess.run([*self.command, "--json"], cwd=self.work, text=True, capture_output=True,
                                timeout=60, **kwargs)
        self.assertEqual(result.returncode, status, result)
        return json.loads(result.stdout)

    def test_package_candidate_proof(self):
        source = self.release_project()
        report = self.inspect_release()
        self.assertIsNone(report["baseline"])
        candidate = report["candidate"]
        self.assertEqual(candidate["api"]["version"], "1.0.0")
        for file in installed_builds.PROJECT:
            self.assertEqual(candidate["inputs"][file], (self.manifest.parent / file).read_text())
        self.assertEqual(candidate["compiler"], subprocess.check_output([self.tool, "--version"], text=True).strip())
        self.assertIn({"phase": "function", "id": "src/main.gilt::identity", "status": "verified"},
                      candidate["proof"]["results"])
        source.write_text(installed_builds.IDENTITY.replace("    x\n", "    7\n"))
        failure = self.inspect_release(1)
        self.assertEqual(failure["status"], "failed")
        witness = next(item["counterexample"] for item in failure["diagnostics"] if item.get("counterexample"))
        self.assertNotEqual(int(witness["x"]), 7)
        human = subprocess.run(self.command, capture_output=True, text=True, timeout=60)
        self.assertEqual(human.returncode, 1)
        self.assertIn("src/main.gilt", human.stderr)
        self.assertIn("x=", human.stderr)
        self.assertEqual(list(self.history.parent.iterdir()), [self.history])

    def set_release_version(self, version):
        manifest = json.loads(self.manifest.read_text())
        manifest["package"]["version"] = version
        self.manifest.write_text(json.dumps(manifest))

    def save_baseline(self):
        record = json.dumps(self.inspect_release()["candidate"]).encode()
        (self.history.parent / "1.0.0.json").write_bytes(record)
        history = json.loads(self.history.read_text())
        history["releases"].append({"version": "1.0.0", "sha256": hashlib.sha256(record).hexdigest()})
        self.history.write_text(json.dumps(history))
        self.command = (self.tool, "package", "diff", *self.command[3:])

    def test_package_diff_content(self):
        source = self.release_project()
        baseline = self.command
        self.command = (self.tool, "package", "diff", *baseline[3:])
        first = self.inspect_release()
        self.assertEqual((first["baseline"], first["minimum_version"]), (None, "1.0.0"))
        self.command = baseline
        self.save_baseline()
        for version in ("1.0.0", "2.0.0"):
            self.set_release_version(version)
            report = self.inspect_release()
            self.assertEqual((report["schema_version"], report["baseline"], report["bump"],
                              report["minimum_version"], report["changes"]), (1, "1.0.0", "unchanged", None, []))
        original = self.manifest.read_text()
        self.manifest.write_text(original + "\n")
        self.assertEqual(self.inspect_release()["bump"], "patch")
        self.manifest.write_text(original)
        guide = source.parent.parent / "guides/start.md"
        guide.parent.mkdir()
        guide.write_text("Keep the original value.\n")
        report = self.inspect_release()
        self.assertEqual((report["bump"], report["minimum_version"]), ("patch", "1.0.1"))

    def export_symbols(self, *symbols):
        manifest = json.loads(self.manifest.read_text())
        manifest["package"]["exports"][0]["symbols"] = symbols
        self.manifest.write_text(json.dumps(manifest))

    def test_package_diff_exports(self):
        source = self.release_project()
        self.save_baseline()
        source.write_text(installed_builds.IDENTITY + "\n" + installed_builds.IDENTITY.replace("identity", "copy"))
        path = self.manifest.parent / "contracts.json"
        contracts = json.loads(path.read_text())
        functions = contracts["src/main.gilt"]["functions"]
        functions["copy"] = functions["identity"]
        path.write_text(json.dumps(contracts))
        report = self.inspect_release()
        self.assertEqual((report["bump"], report["changes"]), ("patch", []))
        self.export_symbols("identity", "copy")
        report = self.inspect_release()
        self.assertEqual((report["bump"], report["minimum_version"]), ("minor", "1.1.0"))
        self.export_symbols("copy")

        def snapshot():
            return {p: (p.stat().st_mtime_ns, p.read_bytes() if p.is_file() else None)
                    for p in self.work.rglob("*")}

        before = snapshot()
        report = self.inspect_release()
        self.assertEqual((report["bump"], report["minimum_version"]), ("major", "2.0.0"))
        changes = {row["id"]: row for row in report["changes"]}
        self.assertEqual(set(changes), {"main.identity", "main.copy"})
        self.assertEqual(changes["main.identity"]["old"]["file"], "src/main.gilt")
        self.assertEqual(changes["main.copy"]["new"]["ensures"], ["(result == x)"])
        human = subprocess.check_output(self.command, text=True)
        for text in ("1.0.0", "major", "2.0.0", "main.copy", "main.identity", "removed", "added",
                     "src/main.gilt:", "ensures (result == x)"):
            self.assertIn(text, human)
        self.assertEqual(before, snapshot())

    def test_package_diff_signature(self):
        source = self.release_project()
        self.export_symbols("identity", "copy")
        for kind in ("Option<u8>", "Result<u8, bool>", "Option<bool>", "bool"):
            source.write_text(installed_builds.IDENTITY + f"\nfn copy(x: {kind}) -> {kind}\n{{\n    x\n}}\n")
            function = {"parameters": [["x", kind]], "returns": kind, "requires": [], "ensures": []}
            contract = json.loads(installed_builds.PROJECT["contracts.json"])
            contract["src/main.gilt"]["functions"]["copy"] = function
            (self.manifest.parent / "contracts.json").write_text(json.dumps(contract))
            if kind == "Option<u8>":
                self.save_baseline()
                continue
            report = self.inspect_release()
            self.assertEqual(report["minimum_version"], "2.0.0")
            change, = report["changes"]
            self.assertEqual(change["old"]["returns"], "Option<u8>")
            self.assertEqual(change["new"]["returns"], kind)
            self.assertIn("layout", change["reason"])

    def test_package_diff_incomplete(self):
        source = self.release_project()
        self.export_symbols("identity", "copy")
        source.write_text(installed_builds.IDENTITY + "\n" + installed_builds.IDENTITY.replace("identity", "copy"))
        path = self.manifest.parent / "contracts.json"
        contracts = json.loads(path.read_text())
        functions = contracts["src/main.gilt"]["functions"]
        functions["copy"] = functions["identity"]
        path.write_text(json.dumps(contracts))
        self.save_baseline()
        self.export_symbols("identity")
        source.write_text(installed_builds.IDENTITY.replace("== x", ">= x"))
        path.write_text(installed_builds.PROJECT["contracts.json"].replace("== x", ">= x"))
        report = self.inspect_release(3)
        self.assertEqual((report["status"], report["bump"], report["minimum_version"]), ("incomplete", "major", None))
        self.assertEqual({row["id"]: row["bump"] for row in report["changes"]},
                         {"main.copy": "major", "main.identity": None})
        human = subprocess.run(self.command, text=True, capture_output=True, timeout=60)
        self.assertEqual(human.returncode, 3)
        for text in ("incomplete", "main.copy", "main.identity", "result == x", "result >= x"):
            self.assertIn(text, human.stdout)

    def test_package_diff_contract_helper(self):
        source = self.release_project()
        contracts = json.loads(installed_builds.PROJECT["contracts.json"])
        functions = contracts["src/main.gilt"]["functions"]
        functions["valid"] = {"parameters": [["x", "u8"]], "returns": "bool", "requires": [], "ensures": []}
        functions["identity"]["requires"] = ["valid(x)"]
        (self.manifest.parent / "contracts.json").write_text(json.dumps(contracts))
        identity = installed_builds.IDENTITY.replace("    ensures", "    requires valid(x);\n    ensures")
        source.write_text("fn valid(x: u8) -> bool\n{\n    (x <= 50)\n}\n\n" + identity)
        self.save_baseline()
        source.write_text(source.read_text().replace("50", "30"))
        report = self.inspect_release(3)
        self.assertIsNone(report["minimum_version"])
        change, = report["changes"]
        self.assertEqual(change["id"], "main.identity")
        self.assertIn("main.valid", change["reason"])

    def test_package_release_history(self):
        source = self.release_project()
        guide = self.manifest.parent / "guides/start.md"
        guide.parent.mkdir()
        guide.write_text("Use identity to keep the value.\n")
        history = json.loads(self.history.read_text())
        self.set_release_version("1.2.0")
        self.assertIn("1.0.0", self.inspect_release(2)["diagnostics"][0]["message"])
        for version in ("1.0.0", "1.2.0", "1.10.0"):
            self.set_release_version(version)
            candidate = self.inspect_release()["candidate"]
            path = self.history.parent / f"{version}.json"
            record = json.dumps(candidate).encode()
            path.write_bytes(record)
            history["releases"].append({"version": version, "sha256": hashlib.sha256(record).hexdigest()})
            self.history.write_text(json.dumps(history))
        guide.write_text("New prose\n")
        self.assertIn("newer", self.inspect_release(2)["diagnostics"][0]["message"])
        self.assertEqual(path.read_bytes(), record)
        self.set_release_version("1.10.1")
        report = self.inspect_release()
        self.assertEqual(report["baseline"]["api"]["version"], "1.10.0")
        self.assertEqual(report["baseline"]["inputs"]["guides/start.md"], "Use identity to keep the value.\n")
        self.assertEqual(report["candidate"]["inputs"]["guides/start.md"], "New prose\n")
        human = subprocess.check_output(self.command, text=True)
        self.assertIn("1.10.0", human)
        self.assertEqual(path.read_bytes(), record)
        path.write_bytes(record.replace(b"Use identity", b"Altered"))
        self.assertIn("digest", self.inspect_release(2)["diagnostics"][0]["message"])
        path.write_bytes(record)
        self.history.write_text(json.dumps(history | {"releases": history["releases"][:-1]}))
        self.assertIn("stale", self.inspect_release(2)["diagnostics"][0]["message"])
        self.history.write_text(json.dumps(history))
        path.unlink()
        self.assertIn("1.10.0", self.inspect_release(2)["diagnostics"][0]["message"])
        self.assertEqual(source.read_text(), installed_builds.IDENTITY)

    def test_package_empty_history(self):
        self.release_project()
        empty = json.loads(self.history.read_text())
        self.history.unlink()
        self.assertIn("history.json", self.inspect_release(2)["diagnostics"][0]["message"])
        for bad in (empty | {"name": "other"}, empty | {"schema_version": 2},
                    empty | {"releases": ""}, empty | {"head": "1.2.0"}):
            self.history.write_text(json.dumps(bad))
            self.assertIn("history", self.inspect_release(2)["diagnostics"][0]["message"])
        self.history.write_text(json.dumps(empty))
        result = self.inspect_release(3, env=os.environ | {"GILT_Z3": str(self.work / "missing")})
        self.assertEqual(result["status"], "incomplete")
        self.assertIn("missing-dependency", json.dumps(result))

    def test_package_private_source(self):
        source = self.release_project()
        other = source.with_name("private.gilt")
        other.write_text(installed_builds.IDENTITY.replace("    x\n", "    7\n"))
        manifest = json.loads(self.manifest.read_text())
        manifest["verify"]["examples"]["src/private.gilt"] = "private-example.gilt"
        self.manifest.write_text(json.dumps(manifest))
        (self.manifest.parent / "private-example.gilt").write_text(installed_builds.PROJECT["expected.gilt"])
        path = self.manifest.parent / "contracts.json"
        contracts = json.loads(path.read_text())
        contracts["src/private.gilt"] = installed_builds.CONTRACT
        path.write_text(json.dumps(contracts))
        failure = self.inspect_release(1)
        self.assertTrue(any(row["file"] == "src/private.gilt" and row.get("counterexample")
                            for row in failure["diagnostics"]))
        other.write_text(installed_builds.IDENTITY)
        candidate = self.inspect_release()["candidate"]
        self.assertEqual(set(candidate["files"]), {"src/main.gilt", "src/private.gilt"})

    def test_package_initialized_project(self):
        self.release_project()
        project = self.work / "sample"
        subprocess.check_output([self.tool, "init", project])
        manifest = project / "gilt.json"
        data = json.loads(manifest.read_text())
        data["package"] = {"name": "shop", "version": "1.0.0",
                           "exports": [{"module": "main", "symbols": ["matches_byte"]}]}
        manifest.write_text(json.dumps(data))
        self.command = (self.tool, "package", "baseline", "--store", self.work / "store", project)
        candidate = self.inspect_release()["candidate"]
        self.assertIn("test seven", candidate["inputs"]["src/main.gilt"])
        self.assertEqual(candidate["files"], ["src/main.gilt"])

    def test_package_staged_release(self):
        source = self.release_project()
        stage = self.work / "stage"
        script = """
            const [module, project, store, stage] = process.argv.slice(1);
            const {verifyCandidate, stageRelease} = await import(module);
            stageRelease(store, stage, verifyCandidate(project), null);
        """
        prepare = ["node", "--input-type=module", "-e", script, self.tool.with_name("release.mjs").as_uri(),
                   self.manifest.parent, self.work / "store", stage]
        subprocess.run(prepare, check=True, timeout=60)
        self.assertEqual(list(self.history.parent.iterdir()), [self.history])
        record = stage / "shop/1.0.0.json"
        original = record.read_bytes()
        again = subprocess.run(prepare, capture_output=True, timeout=60)
        self.assertNotEqual(again.returncode, 0)
        self.assertEqual(record.read_bytes(), original)
        self.command = (*self.command[:-1], stage)
        self.set_release_version("1.1.0")
        source.write_text(installed_builds.IDENTITY.replace("== x", ">= x"))
        contracts = self.manifest.parent / "contracts.json"
        contracts.write_text(contracts.read_text().replace("== x", ">= x"))
        report = self.inspect_release()
        self.assertEqual(report["baseline"]["inputs"]["src/main.gilt"], installed_builds.IDENTITY)
        self.assertEqual(report["candidate"]["api"]["exports"]["main.identity"]["ensures"], ["(result >= x)"])
