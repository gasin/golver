"""Prepare joint-target differential tests from 9x9 corner runs or a 3x3 corner."""
import argparse
import itertools
import json
import random
from pathlib import Path

from .generate_tsumego import adjacent, chains, coords, points


def emit(label, turn, black, white, area, original=None):
    # Preserve the generator's representative on its original target chain.
    goals = {original if original in c else min(c, key=lambda p: (p[1], p[0]))
             for c in chains(black)}
    if len(goals) >= 2:
        print(label, turn, *(''.join(coords(s)) for s in (black, white, goals, area)))


def small_corner():
    area = set(itertools.product(range(3), repeat=2))
    wall = adjacent(area) | {(3, 3)}
    for i, layout in enumerate(itertools.product('.BW', repeat=9)):
        cells = dict(zip(sorted(area), layout))
        black = {p for p in area if cells[p] == 'B'}
        white = wall | {p for p in area if cells[p] == 'W'}
        if all(adjacent(c) - black - white for s in (black, white) for c in chains(s)):
            for turn in 'BW':
                emit(f'small-{i}', turn, black, white, area)


def varied_corner():
    """Exercise partial target sets and restricted move areas on mixed 4x3 boards."""
    rng = random.Random(78)
    area = set(itertools.product(range(4), range(3)))
    wall = adjacent(area) | {(4, 3)}
    n = 0
    while n < 5000:
        black = set(rng.sample(sorted(area), rng.randrange(2, 7)))
        inside = rng.randrange(min(5, 11 - len(black)))
        white = wall | set(rng.sample(sorted(area - black), inside))
        groups = list(chains(black))
        if len(groups) < 2 or any(not adjacent(c) - black - white
                                  for c in groups + list(chains(white))):
            continue
        goals = {min(c) for c in rng.sample(groups, rng.randint(2, len(groups)))}
        region = area - set(rng.sample(sorted(area), rng.randint(0, 2)))
        for turn in 'BW':
            print(f'varied-{n}', turn, *(''.join(coords(s)) for s in (black, white, goals, region)))
        n += 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('files', nargs='*', type=Path, help='puzzles.jsonl files (default: 3x3)')
    parser.add_argument('--varied', action='store_true', help='sample mixed 4x3 corners')
    args = parser.parse_args()
    if args.varied:
        if args.files:
            parser.error('--varied takes no input files')
        return varied_corner()
    if not args.files:
        small_corner()
    for index, path in enumerate(args.files):
        with path.open(encoding='utf-8') as rows:
            for n, line in enumerate(rows, 1):
                p = json.loads(line)
                original, = points([p['target']])
                black = points(p['black'])
                if original not in black:
                    raise ValueError(f'{path}:{n}: expected a black target')
                emit(f'{index}-{n}', p['turn'], black, points(p['white']),
                     points(p['area']), original)


if __name__ == '__main__':
    main()
