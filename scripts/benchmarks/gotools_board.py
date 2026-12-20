"""Map enclosed 19×19 GoTools setups to golver's single-chain local game."""


AXIS = "abcdefghijklmnopqrs"
BOARD = frozenset(x + y for x in AXIS for y in AXIS)
EDGE = frozenset(p for p in BOARD if 'a' in p or 's' in p)
NEIGHBORS = {
    x + y: tuple(
        AXIS[i + dx] + AXIS[j + dy]
        for dx, dy in ((0, 1), (0, -1), (1, 0), (-1, 0))
        if 0 <= i + dx < 19 and 0 <= j + dy < 19
    )
    for i, x in enumerate(AXIS) for j, y in enumerate(AXIS)
}


class UnsupportedPosition(ValueError):
    """The message is the stable reason counted in preparation statistics."""

    @property
    def reason(self):
        return str(self)


def connected(start, allowed):
    reached = {start}
    frontier = [start]
    while frontier:
        for neighbor in NEIGHBORS[frontier.pop()]:
            if neighbor in allowed and neighbor not in reached:
                reached.add(neighbor)
                frontier.append(neighbor)
    return reached


def find_exterior(empty):
    # Only one component can cover over half the board. Edge contact rules
    # out counting a large hole in an enclosing ring as the exterior.
    starts = set(EDGE & empty)
    while starts:
        component = connected(starts.pop(), empty)
        if len(component) > len(BOARD) // 2:
            return component
        starts.difference_update(component)
    raise UnsupportedPosition("no_clear_exterior")


def local_position(problem):
    occupied = problem.black | problem.white
    empty = BOARD - occupied
    exterior = find_exterior(empty)
    boundary = set()
    wall_colors = set()
    inner_chains = []
    for color, stones in (("B", problem.black), ("W", problem.white)):
        remaining = set(stones)
        while remaining:
            chain = connected(remaining.pop(), stones)
            remaining.difference_update(chain)
            liberties = {q for p in chain for q in NEIGHBORS[p] if q in empty}
            if not liberties:
                raise UnsupportedPosition("chain_without_liberties")
            if liberties.isdisjoint(exterior):
                inner_chains.append((color, chain))
            else:
                boundary.update(chain)
                wall_colors.add(color)

    if problem.targets:
        marks = set(problem.targets)
        if marks & boundary:
            raise UnsupportedPosition("marked_exterior_chain")
        eligible = [chain for _, chain in inner_chains if marks <= chain]
        if not eligible:
            raise UnsupportedPosition("multiple_target_chains")
        target = min(marks)
    else:
        if len(wall_colors) != 1:
            raise UnsupportedPosition("ambiguous_wall_color")
        candidates = [chain for color, chain in inner_chains if color not in wall_colors]
        if not candidates:
            raise UnsupportedPosition("no_enclosed_defender")
        largest_size = max(map(len, candidates))
        # Use the first SGF coordinate (column, then row) among equally large chains.
        target = min(min(chain) for chain in candidates if len(chain) == largest_size)

    # Capturable interior stones of both colors belong to XQ. In particular
    # the opponent may play on the vacated point after an interior capture.
    # Boundary chains retain an exterior liberty outside XQ, so golver
    # already treats them as permanent without explicit MA markers.
    domain = connected(target, BOARD - exterior - boundary)
    return target, frozenset(domain)


def make_sgf(problem, target, points, turn):
    if turn not in {"B", "W"}:
        raise ValueError("turn must be B or W")

    def prop(name, values):
        return name + "".join(f"[{p}]" for p in sorted(values)) if values else ""

    return (
        "(;FF[4]GM[1]AP[golver-private-gotools:1]SZ[19]"
        + f"PL[{turn}]"
        + prop("AB", problem.black)
        + prop("AW", problem.white)
        + f"TR[{target}]"
        + prop("XQ", points)
        + ")\n"
    )
