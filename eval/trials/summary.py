"""Tab-separated report. No imputation or pooling across feedback conditions."""

from collections import defaultdict
import json
from statistics import mean

from .events import tokens
from .runner import DELIVERIES

TOKEN_COLUMNS = ("input_uncached", "input_cached", "output", "reasoning", "images", "total")


def figure(values, partial=0, denominator=None):
    known = [n for n in values if n is not None]
    missing = len(values) - len(known)
    if not known or denominator == 0:
        text = "NA"
    elif denominator is not None:
        text = f"{sum(known)/denominator:.2f}"
    else:
        text = f"{mean(known):.2f}[{min(known):.2f}..{max(known):.2f}]"
    if missing or partial:
        text += f" (missing={missing}, partial={partial})"
    return text


def row(phases):
    count = len(phases)
    ran = [p for p in phases if p.get("ran", True)]
    verified = sum(p["verified"] for p in ran)
    accepted = sum(p["delivery"]["accepted"] for p in ran)
    rebuilt = sum(p["rebuild"]["grade"]["accepted"] and p["rebuild"]["ok"] for p in ran)
    result = dict(n=count, not_run=count - len(ran), accepted=accepted, rebuilt=rebuilt,
                  verified=verified, failures=count - verified, timeouts=sum(p["timeout"] for p in ran),
                  restarts=sum(p["restarts"] for p in ran))
    for key in ("seconds", "runs", "failed_runs", "sheet_count", "peak_bytes", *TOKEN_COLUMNS):
        if key in TOKEN_COLUMNS:
            values = [p["tokens"].get(key) for p in ran]
            partial = sum(p.get("tokens_partial", False) and n is not None
                          for p, n in zip(ran, values))
        else:
            values, partial = [p[key] for p in ran], 0
        result[key] = figure(values, partial)
        if key in ("seconds", "input_uncached", "input_cached", "output"):
            result[key + "/verified"] = figure(values, partial, verified)
    return result


def tables(trials):
    groups = defaultdict(list)
    scores = defaultdict(lambda: defaultdict(list))
    for trial in trials:
        if trial["status"] != "complete":
            continue
        for phase in DELIVERIES:
            cohort = (phase, trial["condition"], trial["sitter"], trial["group"])
            scores[cohort][trial["assignment"]].append(trial["phases"][phase]["verified"])
            for task in (trial["assignment"], "ALL"):
                key = (phase, trial["condition"], trial["sitter"], trial["language"],
                       trial["group"], task)
                groups[key].append(trial["phases"][phase])
    for key in sorted(groups):
        yield key, row(groups[key])
        phase, condition, sitter, lang, group, task = key
        cohort = scores[phase, condition, sitter, group]
        if task == "ALL" and len(cohort) > 1:
            # Remove the same task for both languages. Break ties by name.
            strongest = min(cohort, key=lambda name: (-mean(cohort[name]), name))
            rest = [p for name in cohort if name != strongest
                    for p in groups.get((*key[:-1], name), [])]
            if rest:
                yield (*key[:-1], "without " + strongest), row(rest)


def show(out):
    paths = sorted((out / "trials").glob("*/trial.json"))
    if not paths:
        raise ValueError(f"no trials under {out}")
    trials, reviews = [], []
    for path in paths:
        trial = json.loads(path.read_bytes())
        for phase, record in trial.get("phases", {}).items():
            for finding in record.get("for_review", []):
                reviews.append((path.parent.name, phase, finding))
            if record.get("withheld"):
                print("WITHHELD", path, phase, *record["withheld"], sep="\t")
        for item in trial.get("cleared", []):
            print("CLEARED", path, *(" ".join(item[key].split()) for key in ("finding", "reason")),
                  sep="\t")
        if trial["status"] != "complete":
            if trial["breaches"]:
                print("INVALID BREACH", path, *trial["breaches"], sep="\t")
            for error in trial.get("errors", []):
                stage = ""
                if "after_action" in error:
                    stage = "after tool activity" if error["after_action"] else "before tool activity"
                print("INVALID " + error["kind"].upper() + " FAILURE", path, error.get("phase", ""),
                      stage, " ".join(error["message"].split()), sep="\t")
            if not trial["breaches"] and not trial.get("errors"):
                print("INVALID INTERRUPTED", path, sep="\t")
        else:
            for phase in trial["phases"].values():
                if "reported_usage" in phase and "input_cached" not in phase["tokens"]:
                    phase["tokens"] = tokens(phase["reported_usage"], trial["sitter"])
            trials.append(trial)
    if reviews:
        print("FOR REVIEW")
        for name, phase, finding in reviews:
            print(name, phase, json.dumps(finding), sep="\t")
    for i, (key, values) in enumerate(tables(trials)):
        if not i:
            print("phase", "condition", "sitter", "language", "group", "task",
                  *values, sep="\t")
        print(*key, *values.values(), sep="\t")
    return 0
