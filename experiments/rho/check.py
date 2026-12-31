"""Check both sides to move and every first move of the three ko fixtures."""
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
CLI = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else HERE.parents[1] / "target/release/tsumego_cli"


def check(path, turn, value, choices):
    source = path.read_text().replace("PL[W]", f"PL[{turn}]")
    with tempfile.TemporaryDirectory() as directory:
        sgf = Path(directory) / path.name
        sgf.write_text(source)
        command = [CLI, "solve", "--sgf", sgf, "--bundled-cnn",
                   "--show-initial-values", "--move-budget", "10000000"]
        output = subprocess.check_output(command, text=True).splitlines()
    expected = {"value=" + value}
    expected.update(f"move {m} {v}" for m, v in choices.items())
    if set(output) != expected:
        raise AssertionError((path.name, turn, set(output) ^ expected))
    print(path.name, turn, value)


# Each row lists the root and all first moves in board order, then pass.
# In independent/W the two cuts tie and passing is inferior.
for name, point, white, black in [
    ("independent", "ah",
     ("Ko(0,1/2)", "Alive", "Ko(0,1/2)", "Ko(0,1/2)", "Ko(1,1/2)", "Ko(1/4,0)"),
     ("Ko(1,1/2)", "Ko(3/4,0)", "Dead", "Dead", "Ko(0,1/2)", "Ko(1,1/2)")),
    ("outer-white", "ae",
     ("Ko(3/4,0)", "Alive", "Alive", "Alive", "Ko(1,1/2)", "Ko(3/4,0)"),
     ("Ko(7/4,0)", "Ko(5/4,0)", "Dead", "Dead", "Ko(5/4,0)", "Ko(7/4,0)")),
    ("outer-black", "ad",
     ("Ko(5/4,0)", "Alive", "Alive", "Alive", "Ko(7/4,0)", "Ko(5/4,0)"),
     ("Ko(9/4,0)", "Ko(7/4,0)", "Dead", "Dead", "Ko(0,1/2)", "Ko(9/4,0)")),
]:
    for turn, row in (("W", white), ("B", black)):
        moves = ("ba", "da", "db", point, "pass")
        check(HERE / (name + ".sgf"), turn, row[0], dict(zip(moves, row[1:], strict=True)))
