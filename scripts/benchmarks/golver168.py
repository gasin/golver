"""Published corner problems, numbered as in the 168-problem booklet."""
import hashlib
import json


def select(manifest, problems):
    cases = manifest["cases"]
    numbers = sorted(set(problems)) if problems else range(1, 169)
    ids = [f"golver-168-{n:03d}" for n in numbers]
    return {name: cases[name]["sgf"].encode("ascii") for name in ids}


def check(manifest, results):
    """Check the entire move table without distributing the answer key."""
    matched, incomplete, changed, nonunique = [], [], [], []
    for row in results:
        if row["mode"] != "initial-values":
            continue
        name = row["case"]
        case = manifest["cases"][name]
        moves = row.get("initial")
        if (not moves or row["value"] == "Unknown" or "pass" not in moves
                or len(moves) != case["legal_moves"]):
            incomplete.append(name)
            continue
        best = [m for m, v in moves.items() if v == row["value"]]
        if len(best) != 1 or best == ["pass"]:
            nonunique.append(name)
            continue
        data = json.dumps([case["sgf"], row["value"], moves], sort_keys=True, separators=(",", ":"))
        if hashlib.sha256(data.encode()).hexdigest() != case["reference_sha256"]:
            changed.append(name)
            continue
        matched.append(row)
    reference = sum(manifest["cases"][row["case"]]["evaluations"] for row in matched)
    actual = sum(row[k] for row in matched for k in ("rule_states", "attack_states", "board_states"))
    return {
        "matched": len(matched),
        "incomplete": incomplete,
        "not_unique_placement": nonunique,
        "changed_values": changed,
        "matched_moves": sum(len(row["initial"]) for row in matched),
        "matched_reference_evaluations": reference,
        "matched_evaluations": actual,
    }
