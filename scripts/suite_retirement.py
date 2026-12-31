import hashlib
import json
from pathlib import Path
import subprocess
import sys
from types import SimpleNamespace

sys.path.append(str(Path(__file__).resolve().parent))
import retirement_inventory
import trial_stages
from linux_default import DRIVERS, parse_json
from linux_manifest import digest
from scripts.suite_qualification import candidate_inputs


def result(status, reason):
    return {"status": status, "reason": reason}


def artifact_checks(args, requirements):
    root = args.receipt.resolve().parent if args.receipt else None
    expected = {}
    if args.receipt and args.receipt_sha256:
        try:
            raw = args.receipt.read_bytes()
            if hashlib.sha256(raw).hexdigest() == args.receipt_sha256:
                record = parse_json(raw)
                expected = {
                    "archive": record["archive_sha256"],
                    "manifest": record["manifest_sha256"],
                    "signature": record["construction"]["signature_sha256"],
                    "allowed-signers": record["construction"]["allowed_signers_sha256"],
                    **{f"stage/{name}": record["stages"][name]["installation_sha256"] for name in DRIVERS},
                }
        except (OSError, KeyError, TypeError, ValueError, RecursionError):
            pass
    files = {
        "receipt": args.receipt,
        "archive": args.archive,
        "manifest": args.archive and Path(f"{args.archive}.json"),
        "signature": args.archive and Path(f"{args.archive}.json.sig"),
        "allowed-signers": root and root / "allowed-signers",
        **{f"stage/{name}": root and root / name for name in DRIVERS},
    }
    expected["receipt"] = args.receipt_sha256
    artifacts = {}
    for name, path in files.items():
        if not path:
            requirements[name] = result("missing", "No input supplied")
            continue
        try:
            actual = trial_stages.installation_digest(path) if name.startswith("stage/") else digest(path)
        except FileNotFoundError:
            requirements[name] = result("missing", "Input absent")
        except (OSError, ValueError):
            requirements[name] = result("failed", "Invalid or unreadable input")
        else:
            artifacts[name] = actual
            if not expected.get(name):
                requirements[name] = result("incomplete", "No pinned digest")
            elif actual != expected[name]:
                requirements[name] = result("stale", "SHA-256 mismatch")
            else:
                requirements[name] = result("passed", "SHA-256 matches the local pin")
    return artifacts


def candidate(args):
    missing = [flag for flag, value in (("--archive", args.archive), ("--receipt", args.receipt),
                                       ("--receipt-sha256", args.receipt_sha256)) if not value]
    if missing:
        return result("missing", "Supply " + ", ".join(missing))
    try:
        candidate_inputs(args)
    except FileNotFoundError:
        return result("missing", "Missing candidate input")
    except (KeyError, TypeError, json.JSONDecodeError, UnicodeError, RecursionError):
        return result("failed", "Invalid manifest or stage receipt")
    except ValueError as error:
        reason = str(error).partition(":")[0]
        stale = any(word in reason for word in ("mismatch", "stale", "differs", "clean tracked tree"))
        return result("stale" if stale else "failed", reason)
    except (OSError, subprocess.CalledProcessError):
        return result("incomplete", "Cannot read candidate inputs")
    return result("passed", "Local trial identity only. Candidate not executed.")


def discovery(path, revision, output, comparison):
    if not path or not path.is_file():
        return result("missing", "Supply the local full discovery summary with --full-summary")
    report, reasons = comparison(SimpleNamespace(profile="full", reuse=path), output)
    if not isinstance(report, dict) or report.get("profile") != "full":
        return result("failed", "Invalid local full discovery record")
    if report.get("revision") != revision:
        reasons.append("selected revision differs from full discovery")
    if not reasons:
        skipped = {row["id"].partition(" (")[0] for row in report["skips"]}
        for case in retirement_inventory.ADDITIONAL_CHECKS["scripts/test_self_host.py"]:
            name = f"test_self_host.SelfHost.{case}"
            if report["selection"].count(name) != 1 or name in skipped:
                reasons.append(f"missing successful run of {name}")
    if not reasons:
        return result("passed", "Local full discovery matches the exact revision and inputs")
    if report.get("tests") == "failed" or report.get("coverage") == "failed":
        status = "failed"
    elif any(reason.startswith(("inputs.", "tools.", "tree", "environment", "dirty working tree",
                                "selected revision", "selection requires")) for reason in reasons):
        status = "stale"
    else:
        status = "incomplete"
    return result(status, ", ".join(reasons))


def decision(requirements):
    freeze = retirement_inventory.FREEZE
    requirements = {
        **requirements,
        "freeze": result("incomplete", f"Unresolved compiler freeze at {freeze['revision']}: {freeze['feature']}"),
    }
    return dict(requirements=requirements, ready=all(row["status"] == "passed" for row in requirements.values()))


def readiness(args, output, comparison):
    head = subprocess.check_output(["git", "--no-replace-objects", "rev-parse", "HEAD"], text=True).strip()
    if args.revision is None:
        args.revision = head
    requirements = {
        "revision": result("passed" if head == args.revision else "stale", f"Checkout revision {head}"),
        "full": discovery(args.full_summary, args.revision, output, comparison),
        "reference": result("missing", "Fresh reference checks including ignored tests"),
        "independent-regressions": result("missing", "Independent replacements for every frozen check"),
        "hosted-reproduction": result("missing", "Compare unsigned archive, source and manifest on isolated hosted runners"),
        "minimum-host": result("missing", "Install and run on native GNU/Linux x86-64 at glibc 2.44"),
        "redistribution": result("missing", "Authenticated review of the distribution inventory"),
        "public-release": result("missing", "Download, verify, install and run a published release"),
        "rust-free-replacement": result("missing", "Verify full discovery and negative cases without Rust"),
    }
    requirements["candidate"] = candidate(args)
    artifacts = artifact_checks(args, requirements)
    scope = {}
    try:
        inventory = retirement_inventory.inventory()
        retirement_inventory.validate(inventory)
    except (OSError, ValueError, KeyError, TypeError, SyntaxError, subprocess.CalledProcessError) as error:
        requirements["inventory"] = result("failed", error.strerror if isinstance(error, OSError) else str(error))
        requirements["parity"] = result("incomplete", "Cannot establish production scope")
    else:
        scope = {key: inventory[key] for key in ("baseline", "commands", "dependencies", "freeze", "additional_checks")}
        requirements["inventory"] = result("passed", "Validated frozen production inventory")
        gaps = []
        for name, row in scope["dependencies"].items():
            if row["status"] == "open":
                gaps.append(name)
        requirements["parity"] = result("incomplete", "Open dependencies: " + ", ".join(gaps))
    for name, row in retirement_inventory.DEPENDENCIES.items():
        if name.startswith(("linux-", "macos-", "windows-")):
            requirements[f"native/{name}"] = result("missing", row["check"])
    return dict(revision=args.revision, artifacts_sha256=artifacts, scope=scope, **decision(requirements))
