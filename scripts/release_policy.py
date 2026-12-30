from dataclasses import dataclass
import re

from compiler_version import validate_version


def _require_names(names):
    if any(not isinstance(name, str) or not name.strip() for name in names):
        raise ValueError("Expected nonempty names")


def require_compatibility(version, differences):
    try:
        validate_version(version)
    except ValueError as error:
        raise ValueError(f"compatibility: {error}") from error
    if differences == ():
        return
    if "-alpha." not in version or differences != ("unsupported exhaustive domain",):
        raise ValueError(f"compatibility: unapproved differences for {version}: {differences}")


@dataclass(frozen=True)
class Candidate:
    version: str
    revision: str
    target: str
    archive_sha256: str
    source_sha256: str
    manifest_sha256: str
    inventory_sha256: str

    def __post_init__(self):
        _require_names((self.version, self.target))
        if not re.fullmatch("[0-9a-f]{40}", self.revision):
            raise ValueError("Expected a full Git revision")
        for digest in (self.archive_sha256, self.source_sha256, self.manifest_sha256,
                       self.inventory_sha256):
            if not re.fullmatch("[0-9a-f]{64}", digest):
                raise ValueError("Expected a SHA-256 digest")


@dataclass(frozen=True)
class Workflow:
    publisher: str
    repository: str
    path: str

    def __post_init__(self):
        _require_names((self.publisher, self.repository, self.path))


@dataclass(frozen=True)
class Review:
    reviewer: str
    decision: str
    inventory_sha256: str


@dataclass(frozen=True)
class Result:
    name: str
    candidate: Candidate
    workflow: Workflow
    status: str
    differences: tuple[str, ...] = ()
    promotion_run: str | None = None


@dataclass(frozen=True)
class Tag:
    repository: str
    name: str
    revision: str
    creator: str
    protected: bool
    on_main: bool


@dataclass(frozen=True)
class Policy:
    reviewers: frozenset[str]
    tag_creators: frozenset[str]
    workflow: Workflow

    def __post_init__(self):
        if not isinstance(self.workflow, Workflow):
            raise ValueError("Missing trusted GitHub workflow")
        for identities in (self.reviewers, self.tag_creators):
            if not isinstance(identities, frozenset):
                raise ValueError("Expected a frozen set of trusted identities")
            _require_names(identities)

    def require_distribution(self, candidate, review, checks):
        if not isinstance(candidate, Candidate):
            raise ValueError("Missing candidate identity")
        if (not isinstance(review, Review) or review.reviewer not in self.reviewers
                or review.decision != "approved"
                or review.inventory_sha256 != candidate.inventory_sha256):
            raise ValueError("Missing or invalid redistribution review")
        self._require_checks(candidate, checks, ("inventory", "matching_source", "privacy"))

    def require_qualification(self, candidate, review, checks):
        self.require_distribution(candidate, review, checks)
        self._require_checks(candidate, checks, (
            "self_hosted", "rust_reference",
            "clean_rebuild", "independent_rebuild", "native_host", "upgrade",
        ))
        result = checks.get("compatibility")
        if not isinstance(result, Result) or result != Result(
                "compatibility", candidate, self.workflow, "passed", result.differences):
            raise ValueError("compatibility: expected a passing check for this candidate and workflow")
        require_compatibility(candidate.version, result.differences)

    def require_promotion_checks(self, candidate, checks, *, host, run):
        if not isinstance(candidate, Candidate):
            raise ValueError("Missing candidate identity")
        if host != candidate.target:
            raise ValueError(f"Promotion host {host} differs from candidate target {candidate.target}")
        if not isinstance(run, str) or not run.strip():
            raise ValueError("Missing promotion run ID")
        self._require_checks(candidate, checks, (
            "self_hosted", "rust_reference", "compatibility", "native_host",
        ), promotion_run=run)

    def require_signing(self, candidate, review, checks, tag, *, performance_claims=()):
        self.require_qualification(candidate, review, checks)
        if not isinstance(performance_claims, tuple):
            raise ValueError("Expected a tuple of performance claims")
        _require_names(performance_claims)
        self._require_checks(candidate, checks, ("performance_claim:" + claim for claim in performance_claims))
        if (not isinstance(tag, Tag) or tag.repository != self.workflow.repository
                or tag.name != "v" + candidate.version or tag.revision != candidate.revision
                or tag.creator not in self.tag_creators
                or tag.protected is not True or tag.on_main is not True):
            raise ValueError("Missing or unauthorized release tag")

    def require_publication(self, candidate, review, checks, tag, *, performance_claims=()):
        self.require_signing(candidate, review, checks, tag, performance_claims=performance_claims)
        self._require_checks(candidate, checks, ("provenance",))

    def _require_checks(self, candidate, checks, names, *, promotion_run=None):
        for name in names:
            if checks.get(name) != Result(name, candidate, self.workflow, "passed",
                                          promotion_run=promotion_run):
                scope = f" in promotion run {promotion_run}" if promotion_run else ""
                raise ValueError(f"{name}: expected a passing check for this candidate and workflow{scope}")
