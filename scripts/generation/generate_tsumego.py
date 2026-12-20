"""Generate original nine-line single-target positions for generate_forced.py."""
import hashlib
import random

SIZE = 9
BOARD = {(x, y) for x in range(SIZE) for y in range(SIZE)}


def adjacent(area):
    return ({(x + dx, y + dy) for x, y in area
             for dx, dy in [(0, 1), (0, -1), (1, 0), (-1, 0)]} & BOARD) - area


def chains(stones):
    remaining = set(stones)
    while remaining:
        chain = {remaining.pop()}
        while more := adjacent(chain) & remaining:
            chain |= more
            remaining -= more
        yield chain


def coord(p):
    return ''.join(chr(i + 97) for i in p)


def coords(area):
    return sorted(map(coord, area))


def family(room):
    """Group dihedral copies, translations and all stone fillings of a room."""
    views = []
    for swap in (False, True):
        for a in (-1, 1):
            for b in (-1, 1):
                cells = [(a*x, b*y) if swap else (a*y, b*x) for x, y in room]
                x0, y0 = map(min, zip(*cells))
                views.append(''.join(coords({(x-x0, y-y0) for x, y in cells})))
    return min(views)


def split(key):
    bucket = int(hashlib.sha256(key.encode()).hexdigest(), 16) % 10
    return 'test' if bucket == 0 else 'dev' if bucket == 1 else 'train'


def proposal(rng):
    # Keep one line of free liberties behind the white wall.
    kind = rng.choice(['corner', 'corner', 'side', 'center'])
    x0, y0 = {'corner': (0, 0), 'side': (3, 0), 'center': (3, 3)}[kind]
    field = {(x, y) for x in range(x0, SIZE-3) for y in range(y0, SIZE-3)}
    room = {(x0, y0)}
    for _ in range(rng.randint(5, min(12, len(field)-1))):
        room.add(rng.choice(sorted(adjacent(room) & field)))
    # Include the diagonal corners to connect the enclosing chain.
    shell = {(x+dx, y+dy) for x, y in room for dx in (-1, 0, 1)
             for dy in (-1, 0, 1)} & BOARD
    target = shell - room
    if len(list(chains(target))) != 1:
        return
    wall = adjacent(shell)
    if any(not adjacent(c) - shell - wall for c in chains(wall)):
        return
    invaders = set(rng.sample(sorted(room), rng.randint(0, min(4, len(room)-5))))
    free = room - invaders
    if any(not adjacent(c) & free for c in chains(invaders)):
        return
    if len(adjacent(target) & free) < 2:
        return
    key = family(room)
    return dict(kind=kind, family=key, split=split(key), black=coords(target),
                white=coords(wall | invaders), target=min(coords(target)), area=coords(shell))


def points(names):
    return {(ord(s[0])-97, ord(s[1])-97) for s in names}


def dame(area, black, white, target):
    """Same four-neighbour test as defense_order::target_dame_regions."""
    wall = set()
    for chain in chains(white):
        if adjacent(chain) - area - white - black:
            wall.update(chain)
    result = set()
    for empty in chains(area - white - black):
        if (empty <= adjacent(wall) & adjacent(target)
                and adjacent(empty) <= target | wall):
            result.update(empty)
    return result


def build(item, area, black, inside, *, target=None, wall=None):
    """Close all exits. Only the designated black chain is the survival goal."""
    if not black or not (black | inside) <= area or black & inside:
        return
    if wall is None:
        wall = adjacent(area)
        # Bridge diagonal joints without creating a dead outside block.
        corners = {q for q in adjacent(wall) - area if len(adjacent({q}) & wall) >= 2}
        if all(adjacent(c) - area - wall - corners for c in chains(wall | corners)):
            wall |= corners
    white = wall | inside
    if any(not adjacent(c) - white - black for c in chains(white)):
        return
    if any(not adjacent(c) - white - area for c in chains(wall)):
        return
    groups = sorted(chains(black), key=lambda c: (-len(c), min(c)))
    if len(groups) > 4 or any(not adjacent(c) - white for c in groups):
        return
    goal = groups[0] if target is None else next((c for c in groups if target in c), None)
    if not goal or len(goal) < 3 or len(adjacent(goal) - white) < 2:
        return
    return dict(item, area=coords(area), black=coords(black), white=coords(white),
                target=coord(target or min(goal)), groups=len(groups),
                dame=coords(dame(area, black, white, goal)))


def varied_proposal(rng):
    item = proposal(rng)
    if not item:
        return
    area, black = points(item['area']), points(item['black'])
    room = area - black
    inside = points(item['white']) & room
    style = rng.choice(['split', 'split', 'outside', 'invasion', 'ko', 'ko'])
    if style == 'split':
        # Leave gaps between groups or a detached supporting stone.
        black -= set(rng.sample(sorted(black), min(len(black)-3, rng.randint(1, 3))))
        remote = sorted(room - inside - adjacent(black))
        if remote and rng.randrange(2):
            black.add(rng.choice(remote))
    elif style == 'outside':
        # Move a section of the wall outwards rather than deleting a defender.
        possible = sorted(q for q in adjacent(area)
                          if max(q) < SIZE-2 and adjacent({q}) & black)
        if not possible:
            return
        area.update(rng.sample(possible, min(len(possible), rng.randint(1, 3))))
    elif style == 'invasion':
        # Place a string of white stones instead of independent points.
        inside = {rng.choice(sorted(room))}
        for _ in range(rng.randint(0, min(4, len(room)-4))):
            inside.add(rng.choice(sorted(adjacent(inside) & room)))
        if rng.randrange(2):
            black.add(rng.choice(sorted(room - inside)))
    else:
        # A local ko mouth is a proposal only. The solver decides its value.
        pairs = [(a, b) for a in sorted(room) for b in sorted(adjacent({a}) & area)]
        a, b = rng.choice(pairs)
        if rng.randrange(2):
            a, b = b, a
        add_black = adjacent({a}) - {b}
        if not add_black <= area:
            return
        add_white = {a} | ((adjacent({b}) - {a}) & area)
        black = (black | add_black) - add_white - {b}
        inside = (inside | add_white) - black - {b}
    if not 4 <= len(area - black - inside) <= 14:
        return
    result = build(item, area, black, inside)
    if not result or (style == 'split' and result['groups'] < 2):
        return
    if style == 'outside' and not result['dame']:
        return
    return dict(result, style=style)


def race_proposal(rng):
    """Propose two opposing chains with both shared and private liberties.

    An initial liberty count cannot establish a capturing race. Check the
    actual lines for capture or escape before selecting a puzzle.
    """
    h, w = rng.choice([(5, 7), (6, 6), (6, 7), (5, 6), (7, 5), (7, 6), (7, 7)])
    area = {(x, y) for x in range(w) for y in range(h)}
    empty_count = rng.randrange(13, 17)
    # Reserve one line between the invaders and the surrounding white wall.
    inner = {(x, y) for x, y in area if x < w - 1 and y < h - 1}
    white = {rng.choice(sorted(inner))}
    for _ in range(rng.randint(3, 8)):
        white.add(rng.choice(sorted(adjacent(white) & inner)))
    if len(white) + empty_count + 6 > len(area):
        return

    boundary = adjacent(white) & area
    free = set(rng.sample(sorted(boundary), rng.randint(3, min(6, len(boundary)))))
    while len(free) < empty_count:
        options = area - free - white - boundary
        if not options:
            return
        if rng.random() < 0.78 and adjacent(free) & options:
            options &= adjacent(free)
        free.add(rng.choice(sorted(options)))

    black = area - free - white
    groups = sorted(chains(black), key=lambda c: (-len(c), min(c)))
    if len(groups) > 4 or any(not adjacent(c) & free for c in groups):
        return
    white_liberties = boundary & free
    candidates = []
    for group in groups:
        border = adjacent(group)
        liberties = border & free
        if len(group) < 4 or len(border & white) < 2 or not 3 <= len(liberties) <= 7:
            continue
        if liberties & white_liberties and liberties - white_liberties and white_liberties - liberties:
            candidates.append(group)
    if not candidates:
        return
    goal = min(rng.choice(candidates))
    item = build(dict(kind='race', family=family(white)), area, black, white, target=goal)
    if item and len(item['dame']) < 4:
        return item


def positions(seed, count, *, varied=False, race=False):
    rng, seen = random.Random(seed), set()
    for _ in range(count * 100):
        item = race_proposal(rng) if race else (varied_proposal(rng) if varied else proposal(rng))
        if item:
            key = tuple(map(tuple, [item['black'], item['white']]))
            if key not in seen:
                seen.add(key)
                yield item
                if len(seen) == count:
                    return
    raise ValueError('candidate pool exhausted')


def sgf(item):
    def points(key):
        return ''.join(f'[{p}]' for p in item[key])
    return (f"(;FF[4]GM[1]SZ[{SIZE}]PL[{item['turn']}]AB{points('black')}"
            f"AW{points('white')}TR[{item['target']}]XQ{points('area')})")
