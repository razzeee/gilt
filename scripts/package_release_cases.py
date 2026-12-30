import fcntl
import hashlib
import json
import os
import shutil
import subprocess

from scripts import installed_builds


class PackageRelease:
    def discount(self, version, limit):
        project = self.manifest.parent
        data = json.loads(self.manifest.read_text())
        data["package"].update(version=version, examples={"main.discount": ["src/main.gilt::typical"]})
        data["package"]["exports"][0]["symbols"] = ["discount"]
        self.manifest.write_text(json.dumps(data))
        requires = f"(x <= {limit})"
        contracts = json.loads(installed_builds.PROJECT["contracts.json"].replace("identity", "discount"))
        contracts["src/main.gilt"]["functions"]["discount"]["requires"] = [requires]
        (project / "contracts.json").write_text(json.dumps(contracts))
        (project / "expected.gilt").write_text("test typical { discount(7) == 7 }\n")
        (project / "src/main.gilt").write_text(
            "//! Shop prices.\n\n/// Return the discount percentage.\n"
            f"fn discount(x: u8) -> u8\n    requires {requires};\n    ensures (result == x);\n"
            "{\n    x\n}\n\ntest typical {\n    (discount(7) == 7)\n}\n")
        self.command = (self.tool, "package", "publish", project, "--store", self.history.parents[1])

    def approve(self):
        publish = self.command
        self.command = (*publish[:2], "baseline", *publish[3:])
        approval = self.inspect_release()["approval"]
        self.command = publish
        store = self.history.parents[1]
        store.chmod(0o700)
        grant = store / "shop.publish"
        grant.write_text(approval + "\n")
        grant.chmod(0o600)

    def test_package_publish_discount(self):
        source = self.release_project()
        self.discount("1.0.0", 50)
        self.approve()
        self.assertEqual(self.inspect_release()["status"], "published")
        docs = self.history.parent / "docs"
        page = docs / "shop-1.0.0.html"
        self.assertIn("Return the discount percentage.", page.read_text())
        old = {file: file.read_bytes() for file in docs.glob("shop-*")}
        record = self.history.parent / "1.0.0.json"
        old[record] = record.read_bytes()
        self.assertEqual((docs / "shop-1.0.0-source-main.gilt").read_bytes(), source.read_bytes())
        self.discount("1.1.0", 100)
        self.approve()
        self.assertEqual(self.inspect_release()["bump"], "minor")
        self.discount("1.1.1", 30)
        self.approve()
        failure = self.inspect_release(2)
        self.assertIn("2.0.0", failure["diagnostics"][0]["message"])
        self.assertFalse((docs / "shop-1.1.1.html").exists())
        self.discount("2.0.0", 30)
        self.approve()
        report = self.inspect_release()
        self.assertEqual(report["baseline"], "1.1.0")
        self.assertTrue(30 < int(report["changes"][0]["witness"]["inputs"]["x"]) <= 100)
        for file, original in old.items():
            self.assertEqual(file.read_bytes(), original)
        for version in ("1.0.0", "1.1.0", "2.0.0"):
            self.assertIn(f"shop-{version}.html", (docs / "search.js").read_text())
            self.assertIn(f"shop-{version}.html", (docs / "index.html").read_text())
            release = json.loads((self.history.parent / f"{version}.json").read_bytes())
            self.assertEqual(release["proof"]["status"], "passed")
            symbol = json.loads((docs / f"shop-{version}.json").read_bytes())["exports"]["main.discount"]
            self.assertEqual(symbol["requires"], release["api"]["exports"]["main.discount"]["requires"])
            self.assertEqual(symbol["examples"][0]["status"], "passed")

    def test_package_publish_approval(self):
        source = self.release_project()
        self.discount("1.0.0", 50)
        empty = self.history.read_bytes()
        self.assertIn("unauthorized", self.inspect_release(2)["diagnostics"][0]["message"])
        self.approve()
        source.write_text(source.read_text().replace("Shop prices", "Changed prices"))
        self.assertIn("stale", self.inspect_release(2)["diagnostics"][0]["message"])
        self.assertEqual(self.history.read_bytes(), empty)
        self.approve()
        result = subprocess.run(self.command, text=True, capture_output=True, timeout=60)
        self.assertEqual(result.returncode, 0, result)
        self.assertIn("Published shop 1.0.0", result.stdout)
        self.assertIn("newer", self.inspect_release(2)["diagnostics"][0]["message"])
        self.discount("1.1.0", 100)
        self.approve()
        self.history.write_bytes(self.history.read_bytes() + b"\n")
        self.assertIn("stale", self.inspect_release(2)["diagnostics"][0]["message"])
        self.assertFalse((self.history.parent / "1.1.0.json").exists())

    def test_package_publish_interrupt(self):
        source = self.release_project()
        self.discount("1.0.0", 50)
        self.approve()
        self.inspect_release()
        self.discount("1.1.0", 100)
        self.approve()
        store = self.history.parents[1]

        def published():
            return {p: p.read_bytes() for p in self.history.parent.rglob("*") if p.is_file()}

        before = published()
        fd = os.open(store, os.O_RDONLY)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX)
            self.assertIn("busy", self.inspect_release(2)["diagnostics"][0]["message"])
        finally:
            os.close(fd)
        solver = self.work / "solver"
        env = dict(os.environ, WORK=str(self.work), REAL=os.environ.get("GILT_Z3") or shutil.which("z3"),
                   GILT_Z3=str(solver))
        for action, error, status in [
                ("cat >/dev/null; echo unknown; exit", "unknown", 3),
                ("echo >> project/src/main.gilt", "changed", 2),
                ("echo >> store/shop/history.json", "stale", 2),
                ("rm -f store/shop.publish", "unauthorized", 2)]:
            solver.write_text(f'#!/bin/sh\nif [ "$PWD" = "$WORK" ]; then {action}; fi\nexec "$REAL" "$@"\n')
            solver.chmod(0o700)
            self.assertIn(error, json.dumps(self.inspect_release(status, env=env)))
            self.history.write_bytes(before[self.history])
            self.assertEqual(published(), before)
            self.discount("1.1.0", 100)
            self.approve()
        interrupt = self.work / "mv"
        interrupt.write_text('#!/bin/sh\nkill -KILL "$PPID"\nexit 1\n')
        interrupt.chmod(0o700)
        result = subprocess.run(self.command, cwd=self.work, capture_output=True, timeout=60,
                                env=dict(os.environ, PATH=f'{self.work}:{os.environ["PATH"]}'))
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(published(), before)
        self.assertEqual(self.inspect_release()["status"], "published")
        self.assertEqual(source.read_bytes(), (self.history.parent / "docs/shop-1.1.0-source-main.gilt").read_bytes())

    def test_package_partial_restore(self):
        self.release_project()
        self.discount("1.0.0", 50)
        guide = self.manifest.parent / "guides/start.md"
        guide.parent.mkdir()
        guide.write_text("[Discount](#main.discount)")
        self.approve()
        self.inspect_release()
        self.discount("1.1.0", 100)
        self.command = (*self.command[:2], "baseline", *self.command[3:])
        history = json.loads(self.history.read_text())
        docs = self.history.parent / "docs"
        for file in ("shop-1.0.0.json", "shop-1.0.0.html", "shop-1.0.0-source-main.gilt", "shop-1.0.0-guide-1.html"):
            path = docs / file
            data = path.read_bytes()
            path.unlink()
            partial = {key: value for key, value in history["docs"].items() if key != file}
            self.history.write_text(json.dumps(history | {"docs": partial}))
            self.assertIn("documentation", self.inspect_release(2)["diagnostics"][0]["message"])
            path.write_bytes(data)
        shutil.rmtree(docs)
        del history["docs"]
        self.history.write_text(json.dumps(history))
        self.assertIn("documentation", self.inspect_release(2)["diagnostics"][0]["message"])

    def test_package_publish_checks(self):
        source = self.release_project()
        self.discount("1.0.0", 50)
        self.approve()
        self.inspect_release()
        self.discount("1.1.0", 100)
        self.approve()
        previous = self.history.read_bytes()
        for file in ("1.0.0.json", "docs/shop-1.0.0.html", "docs/search.js"):
            path = self.history.parent / file
            original = path.read_bytes()
            path.write_bytes(original + b" ")
            self.assertIn("digest", self.inspect_release(2)["diagnostics"][0]["message"])
            path.write_bytes(original)
        self.assertEqual(self.inspect_release(3, env=dict(os.environ, GILT_Z3=str(self.work / "missing")))["status"],
                         "incomplete")
        original = source.read_text()
        source.write_text(original.replace("    x\n", "    1\n"))
        self.assertEqual(self.inspect_release(1)["status"], "failed")
        source.write_text(original.replace("/// Return the discount percentage.\n", ""))
        self.approve()
        self.assertEqual(self.inspect_release(1)["diagnostics"][0]["code"], "missing-description")
        source.write_text(original)
        guides = self.manifest.parent / "guides"
        guides.mkdir()
        (guides / "start.md").write_text("# Start\n\n[Discount](#main.missing)\n[Again](#main.missing)\n")
        self.approve()
        issues = self.inspect_release(1)["diagnostics"]
        self.assertEqual(len(issues), 2)
        human = subprocess.run(self.command, text=True, capture_output=True)
        self.assertEqual(human.returncode, 1)
        for issue in issues:
            self.assertEqual(issue["code"], "broken-link")
            self.assertIn(f"shop 1.1.0: guides/start.md: bytes {issue['start']}..{issue['end']}", human.stderr)
        self.assertEqual(self.history.read_bytes(), previous)
        self.assertFalse((self.history.parent / "1.1.0.json").exists())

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

    def test_documented_package_candidate(self):
        source = self.release_project()
        text = ("//! Quantities for shop orders.\n\n"
                "/// Keep the quantity.\n" + installed_builds.IDENTITY +
                "\ntest boundary {\n    (identity(255) == 255)\n}\n")
        manifest = json.loads(self.manifest.read_text())
        manifest["package"]["examples"] = {"main.identity": ["src/main.gilt::boundary"]}
        self.manifest.write_text(json.dumps(manifest))
        source.write_text(text.replace("\n\n///", "\n///"))
        failure = self.inspect_release(1)
        self.assertIn("fmt", [row["code"] for row in failure["diagnostics"]])
        source.write_text(text)
        candidate = self.inspect_release()["candidate"]
        self.assertEqual(candidate["inputs"]["src/main.gilt"], text)
        preview = subprocess.run([self.tool, "docs", self.manifest.parent, "--json"],
                                 cwd=self.work, text=True, capture_output=True, timeout=60)
        self.assertEqual(preview.returncode, 0, preview)
        docs = json.loads(preview.stdout)
        self.assertEqual(docs["modules"]["main"]["overview"], "Quantities for shop orders.")
        symbol = docs["exports"]["main.identity"]
        self.assertEqual(symbol["description"], "Keep the quantity.")
        self.assertEqual(symbol["proof"]["status"], "verified")
        example, = symbol["examples"]
        self.assertEqual(example["expression"], "(identity(255) == 255)")
        self.assertEqual((example["inputs"], example["expected"], example["status"]), (["255"], "255", "passed"))
        self.assertEqual(source.read_bytes(), text.encode())
        source.write_text(text.replace("    x\n", "    255\n"))
        self.assertTrue(any(row.get("counterexample") for row in self.inspect_release(1)["diagnostics"]))

    def set_release_version(self, version):
        manifest = json.loads(self.manifest.read_text())
        manifest["package"]["version"] = version
        self.manifest.write_text(json.dumps(manifest))

    def write_record(self, candidate):
        version = candidate["api"]["version"]
        record = json.dumps(candidate).encode()
        (self.history.parent / f"{version}.json").write_bytes(record)
        history = json.loads(self.history.read_text())
        if history["releases"] and history["releases"][-1]["version"] == version:
            history["releases"].pop()
        history["releases"].append({"version": version, "sha256": hashlib.sha256(record).hexdigest()})
        self.history.write_text(json.dumps(history))
        return record

    def save_baseline(self):
        self.store_candidate()
        self.command = (self.tool, "package", "diff", *self.command[3:])

    def store_candidate(self):
        candidate = self.inspect_release()["candidate"]
        subprocess.run([self.tool, "docs", self.manifest.parent], check=True, capture_output=True)
        site = self.manifest.parent / ".gilt/docs"
        docs = self.history.parent / "docs"
        docs.mkdir(exist_ok=True)
        for path in site.iterdir():
            if not path.name.startswith("."):
                shutil.copyfile(path, docs / path.name)
        shutil.rmtree(site)
        history = json.loads(self.history.read_text())
        history["docs"] = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in docs.iterdir()}
        self.history.write_text(json.dumps(history))
        return self.write_record(candidate)

    def test_package_inconsistent_record(self):
        self.release_project()
        self.discount("1.0.0", 50)
        self.approve()
        self.inspect_release()
        original = (self.history.parent / "1.0.0.json").read_bytes()
        self.discount("2.0.0", 30)
        self.command = (*self.command[:2], "diff", *self.command[3:])
        for field in ("api", "proof", "definitions"):
            record = json.loads(original)
            if field == "api":
                record["api"]["exports"]["main.discount"]["requires"] = ["(x <= 30)"]
            elif field == "definitions":
                record["api"]["definitions"]["main.valid"] = {"body": "true"}
            else:
                record["proof"]["results"] = [row for row in record["proof"]["results"]
                                              if row["phase"] != "trusted-example"]
            self.write_record(record)
            self.assertIn("evidence", self.inspect_release(2)["diagnostics"][0]["message"])
        self.write_record(json.loads(original))
        self.assertEqual(self.inspect_release()["minimum_version"], "2.0.0")

    def test_docs_removed_export(self):
        source = self.release_project()
        self.discount("1.0.0", 50)
        guide = self.manifest.parent / "guides/start.md"
        guide.parent.mkdir()
        guide.write_text("[Discount](index.html#main.discount) and [again](./index.html#main.discount)")
        self.approve()
        self.inspect_release()
        site = self.history.parent / "docs"
        old = site / "shop-1.0.0-guide-1.html"
        original = old.read_bytes()
        guide.unlink()
        self.discount("2.0.0", 50)
        for path in (source, self.manifest, self.manifest.parent / "contracts.json", self.manifest.parent / "expected.gilt"):
            path.write_text(path.read_text().replace("discount", "rebate"))
        self.approve()
        self.inspect_release()
        self.assertEqual(old.read_bytes(), original)
        self.assertEqual(original.count(b'href="shop-1.0.0.html#main.discount"'), 3)
        docs = json.loads((site / "shop-2.0.0.json").read_bytes())
        removal, = docs["removals"]
        self.assertEqual((removal["id"], removal["reason"], removal["new"]), ("main.discount", "export removed", None))
        self.assertEqual(removal["old"]["requires"], ["(x <= 50)"])
        html = (site / "shop-2.0.0.html").read_text()
        for text in ("Removed exports", "main.discount", "export removed", "requires (x &lt;= 50)"):
            self.assertIn(text, html)

    def test_docs_contract_history(self):
        source = self.release_project()
        self.save_baseline()
        self.set_release_version("2.0.0")
        for path in (source, self.manifest.parent / "contracts.json"):
            path.write_text(path.read_text().replace("== x", ">= x"))
        change, = self.inspect_release()["changes"]
        self.assertEqual(change["reason"], "weaker result guarantee")
        self.command = (self.tool, "docs", *self.command[3:])
        docs = self.inspect_release()
        symbol = docs["exports"]["main.identity"]
        self.assertEqual(symbol["introduced"], "1.0.0")
        self.assertEqual(symbol["history"], [dict(change, baseline="1.0.0", version="2.0.0")])
        self.assertFalse((self.manifest.parent / ".gilt/docs").exists())
        subprocess.run(self.command, check=True, capture_output=True, timeout=60)
        html = (self.manifest.parent / ".gilt/docs/index.html").read_text()
        for text in ("Introduced in 1.0.0", "weaker result guarantee", "Allowed result",
                     "ensures (result == x)", "ensures (result &gt;= x)", "major"):
            self.assertIn(text, html)

    def test_docs_check_versioned_links(self):
        source = self.release_project()
        source.write_text("//! Numbers.\n\n/// Return the input.\n" + installed_builds.IDENTITY)
        self.save_baseline()
        self.set_release_version("1.1.0")
        guide = self.manifest.parent / "guides/start.md"
        guide.parent.mkdir()
        args = (*self.command[3:], "--json")
        guide.write_text("[Earlier API](shop-1.0.0.html#main.identity)")
        self.check_docs(0, *args)
        guide.write_text("[Earlier API](shop-1.0.0.html#main.copy)")
        issue, = json.loads(self.check_docs(1, *args).stdout)["diagnostics"]
        self.assertIn("shop-1.0.0.html#main.copy", issue["message"])

    def test_docs_versioned_pages(self):
        source = self.release_project()
        original = source.read_bytes()
        docs = (self.tool, "docs", *self.command[3:])
        subprocess.run(docs, check=True, capture_output=True, timeout=60)
        site = self.manifest.parent / ".gilt/docs"
        frozen = {p.name: p.read_bytes() for p in site.glob("shop-1.0.0*")}
        self.assertIn("shop-1.0.0.html", frozen)
        self.assertIn("shop-1.0.0.json", frozen)
        catalog = (site / "search.js").read_bytes()
        self.save_baseline()
        self.set_release_version("1.1.0")
        source.write_text(installed_builds.IDENTITY + "\n" + installed_builds.IDENTITY.replace("identity", "copy"))
        self.export_symbols("identity", "copy")
        subprocess.run(docs, check=True, capture_output=True, timeout=60)
        offline = shutil.copytree(site, self.work / "offline")
        for file, data in frozen.items():
            self.assertEqual((offline / file).read_bytes(), data)
        self.assertNotEqual(catalog, (offline / "search.js").read_bytes())
        for version, data in [("1.0.0", original), ("1.1.0", source.read_bytes())]:
            page = f"shop-{version}.html"
            html = (offline / page).read_text()
            record = json.loads((offline / f"shop-{version}.json").read_bytes())
            entry = record["exports"]["main.identity"]
            self.assertIn(f'href="{page}#main.identity"', html)
            self.assertIn(f'href="{entry["source"]}"', html)
            self.assertEqual((offline / entry["source"]).read_bytes(), data)
        self.assertEqual(record["exports"]["main.copy"]["introduced"], "1.1.0")
        self.assertEqual(record["exports"]["main.copy"]["history"][0]["reason"], "export added")
        self.assertEqual(record, json.loads(subprocess.check_output([*docs, "--json"])))
        switches = subprocess.check_output(["node", "-e",
            "const code = require('fs').readFileSync('search.js', 'utf8');"
            "const versions = require('vm').runInNewContext(code + '\\nversionsFor');"
            "console.log(JSON.stringify(['main.identity','main.copy'].map(id => versions('shop',id))))"],
            cwd=offline)
        identity, copy = json.loads(switches)
        self.assertEqual([v["href"] for v in identity],
                         ["shop-1.0.0.html#main.identity", "shop-1.1.0.html#main.identity"])
        self.assertEqual(copy[0], {"version": "1.0.0", "href": None})
        self.assertEqual(copy[1]["href"], "shop-1.1.0.html#main.copy")

    def release_bytes(self):
        return {p: p.read_bytes() for p in self.work.rglob("*") if p.is_file()}

    def test_package_external_store(self):
        self.release_project()
        self.set_release_version("2.0.0")
        project = self.manifest.parent
        inside = shutil.copytree(self.history.parents[1], project / "releases")
        alias = self.work / "alias"
        alias.symlink_to(inside)
        original = self.manifest.read_bytes()
        for store in (inside, alias, project):
            for operation in (("package", "bump"), ("package", "baseline"), ("docs",)):
                self.command = (self.tool, *operation, project, "--store", store)
                self.assertIn("outside", self.inspect_release(2)["diagnostics"][0]["message"])
                self.assertEqual(self.manifest.read_bytes(), original)

    def test_package_bump_initial(self):
        source = self.release_project()
        self.command = (self.tool, "package", "bump", source.parent, *self.command[4:])
        self.set_release_version("0.3.8")
        self.manifest.write_bytes(self.manifest.read_bytes().replace(b'"version": ', b'"version" :\r\n  ') + b"\r\n")
        self.manifest.chmod(0o640)
        expected = self.release_bytes()
        expected[self.manifest] = expected[self.manifest].replace(b'"0.3.8"', b'"1.0.0"')
        report = self.inspect_release()
        self.assertEqual((report["bump"], report["version"], report["updated"]), ("initial", "1.0.0", True))
        self.assertEqual(expected, self.release_bytes())
        self.assertEqual(self.manifest.stat().st_mode & 0o777, 0o640)

    def test_package_bump_levels(self):
        source = self.release_project()
        baseline = self.command
        self.save_baseline()
        self.set_release_version("1.2.3")
        self.command = baseline
        self.save_baseline()
        self.command = (self.tool, "package", "bump", *baseline[3:])
        self.set_release_version("9.9.9")
        before = self.release_bytes()
        self.assertFalse(self.inspect_release()["updated"])
        self.assertEqual(before, self.release_bytes())
        source.write_text(installed_builds.IDENTITY + "\n" + installed_builds.IDENTITY.replace("identity", "copy"))
        path = self.manifest.parent / "contracts.json"
        contracts = json.loads(path.read_text())
        functions = contracts["src/main.gilt"]["functions"]
        functions["copy"] = functions["identity"]
        path.write_text(json.dumps(contracts))
        for symbols, version in [(("identity",), "1.2.4"), (("identity", "copy"), "1.3.0"), (("copy",), "2.0.0")]:
            self.export_symbols(*symbols)
            self.set_release_version("9.9.9")
            expected = self.release_bytes()
            expected[self.manifest] = expected[self.manifest].replace(b"9.9.9", version.encode())
            self.assertIn(f"package.version set to {version}", subprocess.check_output(self.command, text=True))
            self.assertEqual(expected, self.release_bytes())
            stat = self.manifest.stat()
            report = self.inspect_release()
            self.assertEqual((report["minimum_version"], report["updated"]), (version, False))
            self.assertEqual(self.manifest.stat().st_ino, stat.st_ino)
            self.assertEqual(self.manifest.stat().st_mtime_ns, stat.st_mtime_ns)
            self.assertEqual(expected, self.release_bytes())

    def test_package_bump_failures(self):
        source = self.release_project()
        self.command = (self.tool, "package", "bump", *self.command[3:])
        self.set_release_version("0.1.0")
        source.write_text(installed_builds.IDENTITY.replace("    x\n", "    7\n"))
        before = self.release_bytes()
        self.assertEqual(self.inspect_release(1)["status"], "failed")
        self.assertEqual(before, self.release_bytes())
        source.write_text(installed_builds.IDENTITY)
        before = self.release_bytes()
        project = self.manifest.parent
        mode = project.stat().st_mode
        try:
            project.chmod(0o555)
            if os.access(project, os.W_OK):
                self.skipTest("directory permissions do not prevent writes")
            failure = self.inspect_release(2)
            self.assertIn("gilt.json", failure["diagnostics"][0]["message"])
            self.assertEqual(before, self.release_bytes())
        finally:
            project.chmod(mode)

    def consumer_upgrade(self):
        source = self.release_project()
        self.save_baseline()
        self.set_release_version("2.0.0")
        (self.work / "shop.gilt").write_bytes(source.read_bytes())
        source.write_text(installed_builds.IDENTITY.replace("    ensures", "    requires (x <= 30);\n    ensures"))
        path = self.manifest.parent / "contracts.json"
        contracts = json.loads(path.read_text())
        contracts["src/main.gilt"]["functions"]["identity"]["requires"] = ["(x <= 30)"]
        path.write_text(json.dumps(contracts))
        package = self.inspect_release()
        (self.work / "modules.json").write_text('[{"file":"shop.gilt"},{"file":"app.gilt","imports":[0]}]')
        self.command = (self.tool, "package", "consumer", *self.command[3:], "--workspace", "modules.json",
                        "--locked", "1.0.0", "--baseline", "trusted.gilt")
        return package

    def caller(self, limit):
        text = (f"fn run(x: u8) -> u8\n    requires (x <= {limit});\n"
                "    ensures (result == x);\n{\n    identity(x)\n}\n"
                "test edge { run(30) == 30 }\n")
        for name in ("app.gilt", "trusted.gilt"):
            (self.work / name).write_text(text)

    def test_package_consumer_upgrade(self):
        package = self.consumer_upgrade()
        self.assertEqual(package["bump"], "major")
        for limit, exit_code, status in [(30, 0, "passed"), (31, 1, "upgrade_failure")]:
            self.caller(limit)
            before = self.release_bytes()
            report = self.inspect_release(exit_code)
            self.assertEqual(report["package"], package)
            self.assertEqual(report["status"], status)
            self.assertEqual(report["locked"]["status"], "passed")
            self.assertEqual(report["calls"], [{"file": "app.gilt", "caller": "run", "callee": "main.identity"}])
            self.assertEqual(self.release_bytes(), before)
        self.assertEqual(int(report["proposed"]["diagnostics"][0]["counterexample"]["x"]), 31)
        human = subprocess.run(self.command, cwd=self.work, text=True, capture_output=True, timeout=60)
        self.assertEqual(human.returncode, 1)
        for item in ("package major", "app.gilt: run calls main.identity", "upgrade_failure", "identity(x)", "31"):
            self.assertIn(item, human.stdout)

    def test_package_consumer_removed_call(self):
        self.consumer_upgrade()
        self.caller(30)
        source = self.manifest.parent / "src/main.gilt"
        contracts = self.manifest.parent / "contracts.json"
        self.export_symbols("copy")
        for private in (True, False):
            source.write_text((installed_builds.IDENTITY + "\n" if private else "") +
                              installed_builds.IDENTITY.replace("identity", "copy"))
            data = json.loads(installed_builds.PROJECT["contracts.json"])
            functions = data["src/main.gilt"]["functions"]
            functions["copy"] = functions["identity"]
            if not private:
                del functions["identity"]
                (self.manifest.parent / "expected.gilt").write_text("test typical { copy(7) == 7 }\n")
            contracts.write_text(json.dumps(data))
            report = self.inspect_release(1)
            self.assertEqual(report["status"], "upgrade_failure")
            self.assertEqual(report["proposed"]["status"], "failed")
            self.assertEqual(report["proposed"]["calls"], report["locked"]["calls"])
            self.assertIn("main.identity", str(report["proposed"]["diagnostics"]))
        app = self.work / "app.gilt"
        app.write_text(app.read_text().replace("identity(x)", "identity(30)"))
        self.assertEqual(self.inspect_release(1)["status"], "existing_failure")

    def test_package_consumer_typed_call(self):
        self.consumer_upgrade()
        self.caller(30)
        (self.manifest.parent / "src/main.gilt").write_text(installed_builds.IDENTITY.replace("u8", "u16"))
        (self.manifest.parent / "contracts.json").write_text(
            installed_builds.PROJECT["contracts.json"].replace("u8", "u16"))
        report = self.inspect_release(1)
        self.assertEqual(report["status"], "upgrade_failure")
        self.assertEqual(report["proposed"]["diagnostics"][0]["source"], "app.gilt")
        self.assertEqual(report["proposed"]["calls"], report["locked"]["calls"])

    def test_package_consumer_baseline_extension(self):
        self.consumer_upgrade()
        self.caller(30)
        alias = self.work / "caller.proof"
        self.command = (*self.command[:-1], alias)
        for linked in (False, True):
            if linked:
                alias.symlink_to(self.work / "trusted.gilt")
            message = self.inspect_release(2)["diagnostics"][0]["message"]
            for text in ("rename", "caller.proof", ".gilt"):
                self.assertIn(text, message)

    def test_package_consumer_existing_failure(self):
        self.consumer_upgrade()
        self.caller(30)
        app = self.work / "app.gilt"
        app.write_text(app.read_text().replace("identity(x)", "identity(30)"))
        report = self.inspect_release(1)
        self.assertEqual(report["status"], "existing_failure")
        self.assertEqual(report["locked"]["status"], "failed")
        self.assertEqual(report["proposed"]["status"], "failed")
        app.write_text(app.read_text().replace("result == x", "result == 30"))
        self.assertEqual(self.inspect_release(3)["status"], "incomplete")

    def test_package_consumer_coverage(self):
        package = self.consumer_upgrade()
        self.caller(30)
        for name, text in [
            ("modules.json", '[{"file":"shop.gilt"},{"file":"app.gilt","imports":[0]},{"file":"extra.gilt"}]'),
            ("shop.gilt", installed_builds.IDENTITY + "\n"),
            ("trusted.gilt", "fn run(x:u8)->u8 {x}\n"),
            ("app.gilt", "fn run(x:u8)->u8 {x}\n"),
        ]:
            path = self.work / name
            original = path.read_bytes()
            path.write_text(text)
            report = self.inspect_release(3)
            self.assertEqual(report["status"], "incomplete")
            self.assertEqual(report["package"], package)
            self.assertEqual(path.read_text(), text)
            path.write_bytes(original)

    def test_package_consumer_weak_guarantee(self):
        self.consumer_upgrade()
        self.caller(30)
        source = self.manifest.parent / "src/main.gilt"
        source.write_text(installed_builds.IDENTITY.replace("== x", ">= x"))
        path = self.manifest.parent / "contracts.json"
        contracts = json.loads(path.read_text())
        contracts["src/main.gilt"]["functions"]["identity"].update(requires=[], ensures=["(result >= x)"])
        path.write_text(json.dumps(contracts))
        report = self.inspect_release(3)
        self.assertEqual(report["locked"]["status"], "passed")
        self.assertEqual(report["proposed"]["status"], "incomplete")
        self.assertEqual(report["package"]["bump"], "major")

    def test_package_consumer_fixed_example(self):
        self.consumer_upgrade()
        self.caller(30)
        for name in ("app.gilt", "trusted.gilt"):
            path = self.work / name
            path.write_text(path.read_text().replace("run(30) == 30", "run(30) == 29"))
        report = self.inspect_release(1)
        self.assertEqual(report["status"], "existing_failure")
        self.assertIn("edge", str(report["locked"]["diagnostics"]))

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
        self.assertEqual(report["changes"], [])
        source.write_text("/// Return the input.\n" + installed_builds.IDENTITY)
        change, = self.inspect_release()["changes"]
        self.assertEqual((change["id"], change["bump"]), ("main.identity", "patch"))
        self.assertIn("documentation", change["reason"])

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

    def test_package_diff_promises(self):
        source = self.release_project()
        path = self.manifest.parent / "contracts.json"

        def promise(limit, guarantee):
            requires = f"(x <= {limit})"
            source.write_text(f"fn identity(x: u8) -> u8\n    requires {requires};\n"
                              f"    ensures {guarantee};\n{{\n    x\n}}\n")
            contracts = json.loads(installed_builds.PROJECT["contracts.json"])
            contracts["src/main.gilt"]["functions"]["identity"].update(
                requires=[requires], ensures=[guarantee])
            path.write_text(json.dumps(contracts))

        def allowed(limit, predicate):
            return {x: {y for y in range(256) if predicate(x, y)} for x in range(limit + 1)}

        promise(50, "(result <= x)")
        old = allowed(50, lambda x, y: y <= x)
        self.save_baseline()
        for limit, expression, predicate in [
                (50, "(x >= result)", lambda x, y: x >= y),
                (50, "(result == x)", lambda x, y: x == y),
                (100, "(result <= x)", lambda x, y: y <= x),
                (30, "(result == x)", lambda x, y: x == y),
                (100, "(result >= 0)", lambda x, y: y >= 0),
                (50, "(result >= 0)", lambda x, y: y >= 0)]:
            promise(limit, expression)
            new = allowed(limit, predicate)
            version = "1.0.1"
            for left, right, expected in [(old, new, "2.0.0"), (new, old, "1.1.0")]:
                if left.keys() - right.keys() or any(right[x] - left[x] for x in left):
                    version = expected
                    break
            report = self.inspect_release()
            self.assertEqual(report["minimum_version"], version, report)
            change, = report["changes"]
            if old == new:
                self.assertNotIn("witness", change)
                continue
            witness = change["witness"]
            x = int(witness["inputs"]["x"])
            if witness["kind"] == "input":
                self.assertIn(x, left.keys() - right.keys())
            else:
                self.assertEqual(witness["kind"], "allowed_result")
                self.assertIn(int(witness["result"]), right[x] - left[x])
                self.assertEqual(witness["allowed_by"], "new" if left is old else "old")
        human = subprocess.check_output(self.command, text=True)
        for text in ("result <= x", "result >= 0", "allowed by new", "not an observed execution", "x="):
            self.assertIn(text, human)
        promise(50, "(result <= x)")
        source.write_text(source.read_text().replace("    x\n", "    if (x == 7) { x } else { 0 }\n"))
        self.assertEqual(self.inspect_release()["minimum_version"], "1.0.1")
        promise(50, "(result >= 0)")
        source.write_text(source.read_text().replace(">= 0", "== 0"))
        path.write_text(path.read_text().replace(">= 0", "== 0"))
        self.assertEqual(self.inspect_release(1)["status"], "failed")

    def test_package_diff_unsafe_result(self):
        source = self.release_project()
        self.save_baseline()
        source.write_text(installed_builds.IDENTITY.replace("(result == x)", "(valid(result) == true)")
                          .replace("    x\n", "    7\n") +
                          "\nfn valid(n: u8) -> bool\n    requires (n <= 50);\n{\n    true\n}\n")
        contracts = json.loads(installed_builds.PROJECT["contracts.json"])
        functions = contracts["src/main.gilt"]["functions"]
        functions["identity"]["ensures"] = ["(valid(result) == true)"]
        functions["valid"] = {"parameters": [["n", "u8"]], "returns": "bool",
                              "requires": ["(n <= 50)"], "ensures": []}
        (self.manifest.parent / "contracts.json").write_text(json.dumps(contracts))
        report = self.inspect_release(3)
        self.assertIsNone(report["minimum_version"])
        self.assertIn("unsafe", report["changes"][0]["reason"])
        change, = report["changes"]
        witness = change["witness"]
        self.assertEqual((witness["kind"], witness["revision"], witness["clause"]),
                         ("unsafe_contract", "new", "ensures"))
        self.assertIn(int(witness["result"]), range(51, 256))
        self.assertIn(int(witness["inputs"]["x"]), range(256))
        self.assertIn("valid(result)", change["expression"])
        self.set_release_version("2.0.0")
        self.command = (*self.command[:2], "publish", *self.command[3:])
        self.approve()
        issue, = self.inspect_release(3)["diagnostics"]
        self.assertEqual(issue["witness"], witness)
        human = subprocess.run(self.command, text=True, capture_output=True)
        self.assertEqual(human.returncode, 3)
        for text in ("main.identity", "new", "ensures", "valid(result)", "hypothetical", "x=", "result="):
            self.assertIn(text, human.stderr)

    def test_package_diff_ranges(self):
        source = self.release_project()
        path = self.manifest.parent / "contracts.json"

        def ranges(parameter, result):
            source.write_text(f"fn identity(x: {parameter}) -> {result}\n{{\n    7\n}}\n")
            contracts = json.loads(installed_builds.PROJECT["contracts.json"])
            contracts["src/main.gilt"]["functions"]["identity"].update(
                parameters=[["x", parameter]], returns=result, ensures=[])
            path.write_text(json.dumps(contracts))

        ranges("u8", "u16")
        self.save_baseline()
        caller = self.work / "typed.gilt"
        for parameter, result in [("u8", "u16"), ("u16", "u16"), ("u8", "u8"), ("u8", "i16")]:
            ranges(parameter, result)
            caller.write_text(source.read_text() + "\nfn run(x: u8) -> u16 {\n    identity(x)\n}\n")
            check = subprocess.run([self.tool, "check", caller], capture_output=True)
            if (parameter, result) == ("u8", "u16"):
                self.assertEqual(check.returncode, 0, check)
                continue
            self.assertNotEqual(check.returncode, 0, check)
            report = self.inspect_release()
            self.assertEqual(report["minimum_version"], "2.0.0")
            self.assertIn("signature", report["changes"][0]["reason"])

    def test_package_diff_boolean(self):
        source = self.release_project()
        path = self.manifest.parent / "contracts.json"
        self.export_symbols("identity", "flag")
        flag = "\nfn flag(enabled: bool) -> bool\n    requires enabled;\n{\n    enabled\n}\n"
        source.write_text(installed_builds.IDENTITY + flag)
        contracts = json.loads(installed_builds.PROJECT["contracts.json"])
        functions = contracts["src/main.gilt"]["functions"]
        functions["flag"] = {"parameters": [["enabled", "bool"]], "returns": "bool",
                             "requires": ["enabled"], "ensures": []}
        path.write_text(json.dumps(contracts))
        self.save_baseline()
        source.write_text(installed_builds.IDENTITY.replace("== x", ">= x") + flag.replace("    requires enabled;\n", ""))
        functions["identity"]["ensures"] = ["(result >= x)"]
        functions["flag"]["requires"] = []
        path.write_text(json.dumps(contracts))
        report = self.inspect_release()
        self.assertEqual(report["minimum_version"], "2.0.0")
        changes = {row["id"]: row for row in report["changes"]}
        self.assertEqual(changes["main.identity"]["bump"], "major")
        self.assertEqual(changes["main.flag"]["bump"], "minor")
        self.assertEqual(changes["main.flag"]["witness"]["inputs"], {"enabled": "false"})

    def test_package_diff_solver(self):
        source = self.release_project()
        self.save_baseline()
        source.write_text(installed_builds.IDENTITY.replace("== x", ">= x"))
        path = self.manifest.parent / "contracts.json"
        path.write_text(installed_builds.PROJECT["contracts.json"].replace("== x", ">= x"))
        solver = self.work / "solver"
        for action, reason in [("exit 124", "timeout"), ("echo unknown", "unknown")]:
            solver.write_text('#!/bin/sh\nif [ "$PWD" != "$WORK" ]; then exec "$REAL" "$@"; fi\n'
                              f'cat >/dev/null\n{action}\n')
            solver.chmod(0o700)
            env = dict(os.environ, WORK=str(self.work), REAL=os.environ.get("GILT_Z3") or shutil.which("z3"),
                       GILT_Z3=str(solver))
            report = self.inspect_release(3, env=env)
            self.assertEqual(report["status"], "incomplete")
            self.assertIsNone(report["minimum_version"])
            self.assertIn(reason, report["changes"][0]["reason"])

    def test_package_diff_incomplete(self):
        source = self.release_project()
        self.export_symbols("identity", "copy", "keep")
        keep = "\nfn keep(x: Option<u8>, n: u8) -> Option<u8>\n    requires (n <= 50);\n{\n    x\n}\n"
        source.write_text(installed_builds.IDENTITY + "\n" + installed_builds.IDENTITY.replace("identity", "copy") + keep)
        path = self.manifest.parent / "contracts.json"
        contracts = json.loads(path.read_text())
        functions = contracts["src/main.gilt"]["functions"]
        functions["copy"] = functions["identity"]
        functions["keep"] = {"parameters": [["x", "Option<u8>"], ["n", "u8"]], "returns": "Option<u8>",
                             "requires": ["(n <= 50)"], "ensures": []}
        path.write_text(json.dumps(contracts))
        self.save_baseline()
        self.export_symbols("identity", "keep")
        source.write_text((installed_builds.IDENTITY.replace("== x", ">= x") + keep).replace("50", "30"))
        del functions["copy"]
        path.write_text(json.dumps(contracts).replace("== x", ">= x").replace("50", "30"))
        report = self.inspect_release(3)
        self.assertEqual((report["status"], report["bump"], report["minimum_version"]), ("incomplete", "major", None))
        self.assertEqual({row["id"]: row["bump"] for row in report["changes"]},
                         {"main.copy": "major", "main.identity": "major", "main.keep": None})
        human = subprocess.run(self.command, text=True, capture_output=True, timeout=60)
        self.assertEqual(human.returncode, 3)
        for text in ("incomplete", "main.copy", "main.identity", "result == x", "result >= x", "unsupported"):
            self.assertIn(text, human.stdout)
        self.command = (self.tool, "package", "bump", *self.command[3:])
        before = self.release_bytes()
        self.assertEqual(self.inspect_release(3), report | {"updated": False})
        self.assertEqual(before, self.release_bytes())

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
        original = source.read_text()
        for limit, version, side in [(30, "2.0.0", "old"), (100, "1.1.0", "new")]:
            source.write_text(original.replace("50", str(limit)))
            report = self.inspect_release()
            self.assertEqual(report["minimum_version"], version)
            change, = report["changes"]
            self.assertEqual(change["id"], "main.identity")
            self.assertIn("main.valid", change["reason"])
            witness = change["witness"]
            self.assertEqual((witness["kind"], witness["allowed_by"]), ("input", side))
            self.assertIn(int(witness["inputs"]["x"]), set(range(51)) ^ set(range(limit + 1)))

    def test_package_release_history(self):
        source = self.release_project()
        guide = self.manifest.parent / "guides/start.md"
        guide.parent.mkdir()
        guide.write_text("Use identity to keep the value.\n")
        self.set_release_version("1.2.0")
        self.assertIn("1.0.0", self.inspect_release(2)["diagnostics"][0]["message"])
        for version in ("1.0.0", "1.2.0", "1.10.0"):
            self.set_release_version(version)
            path = self.history.parent / f"{version}.json"
            record = self.store_candidate()
        history = json.loads(self.history.read_text())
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
            const {releaseDocs, renderSite} = await import(new URL("docs.mjs", module));
            const candidate = verifyCandidate(project);
            stageRelease(store, stage, candidate, null, renderSite(releaseDocs([candidate])));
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
