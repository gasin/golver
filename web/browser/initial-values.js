export function compareValues(left, right) {
  const order = { Dead: 0, Ko: 1, Alive: 2 };
  const difference = order[left.result] - order[right.result];
  if (difference || left.result !== 'Ko') return difference;

  for (let index = 0; index < left.ko.length; index++) {
    const [a, b = '1'] = left.ko[index].split('/');
    const [c, d = '1'] = right.ko[index].split('/');
    const delta = BigInt(a) * BigInt(d) - BigInt(c) * BigInt(b);
    if (delta !== 0n) return delta > 0n ? 1 : -1;
  }
  return 0;
}

export function initialValueText(value) {
  return value.result === 'Ko' ? `Ko(${value.ko.join(',')})` : value.result;
}

export function orderedInitialValues(entries, defending) {
  return [...entries]
    .sort(([, a], [, b]) => defending ? compareValues(b, a) : compareValues(a, b));
}
