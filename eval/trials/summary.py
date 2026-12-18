"""Tab-separated report. No imputation or pooling across feedback conditions."""

from collections import defaultdict
import json
from statistics import mean

from .events import TOKEN_FIELDS
from .runner import DELIVERIES


def spread(values):
    if any(value is None for value in values):
        return "NA"
    return f"{mean(values):.2f}[{min(values):.2f}..{max(values):.2f}]"


def row(phases):
    count = len(phases)
    verified = sum(p["verified"] for p in phases)
    accepted = sum(p["delivery"]["accepted"] for p in phases)
    rebuilt = sum(p["rebuild"]["grade"]["accepted"] and p["rebuild"]["ok"] for p in phases)
    result = dict(n=count, accepted=accepted, rebuilt=rebuilt, verified=verified,
                  failures=count - verified, timeouts=sum(p["timeout"] for p in phases),
                  restarts=sum(p["restarts"] for p in phases))
    for key in ("seconds", "runs", "failed_runs", "sheet_count", "peak_bytes"):
        result[key] = spread([p[key] for p in phases])
    for key in TOKEN_FIELDS:
        result[key] = spread([p["tokens"][key] for p in phases])
    for key in ("seconds", "input", "output"):
        values = [p[key] if key == "seconds" else p["tokens"][key] for p in phases]
        result[key + "/verified"] = (f"{sum(values)/verified:.2f}"
                                     if verified and None not in values else "NA")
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
    trials = []
    for path in paths:
        trial = json.loads(path.read_bytes())
        if trial["status"] != "complete":
            print("INVALID", path, *(trial["breaches"] or ["interrupted"]), sep="\t")
        else:
            trials.append(trial)
    for i, (key, values) in enumerate(tables(trials)):
        if not i:
            print("phase", "condition", "sitter", "language", "group", "task",
                  *values, sep="\t")
        print(*key, *values.values(), sep="\t")
    return 0
