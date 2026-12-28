"""Check both sides to move and every first move of the three ko fixtures."""
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
CLI = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else HERE.parents[1] / "target/release/tsumego_cli"


def ko(n):
    sign = "-" if n < 0 else ""
    return f"Ko({sign}1/2,0,{abs(n)}/2,{sign}1/4,0)"


def check(path, turn, choices):
    source = path.read_text().replace("PL[W]", f"PL[{turn}]")
    with tempfile.TemporaryDirectory() as directory:
        sgf = Path(directory) / path.name
        sgf.write_text(source)
        command = [CLI, "solve", "--sgf", sgf, "--bundled-cnn",
                   "--show-initial-values", "--move-budget", "10000000"]
        output = subprocess.check_output(command, text=True).splitlines()
    expected = {"value=" + choices["pass"]}
    expected.update(f"move {m} {v}" for m, v in choices.items())
    if set(output) != expected:
        raise AssertionError((path.name, turn, set(output) ^ expected))
    print(path.name, turn, choices["pass"])


for name, point, rho2, after, reply, ba in [
    ("independent", "ah", 3, 3, -3, -5),
    ("outer-white", "ae", 5, 3, -7, -7),
    ("outer-black", "ad", 7, 5, -3, -9),
]:
    shape = HERE / (name + ".sgf")
    cut = "Ko(0,1/2,0,0,1/4)" if name == "independent" else "Alive"
    check(shape, "W", {"pass": ko(-rho2), "da": cut, "db": cut,
                       "ba": "Alive", point: ko(after)})
    check(shape, "B", {"pass": ko(rho2), "da": "Dead", "db": "Dead",
                       "ba": ko(ba), point: ko(reply)})
