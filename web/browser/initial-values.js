function canonicalFraction(x) {
  if (typeof x !== 'string' || !/^(?:0|-?[1-9]\d*(?:\/[1-9]\d*)?)$/.test(x)) return false;
  if (!x.includes('/')) return true;
  let [a, b] = x.split('/').map(BigInt);
  if (b === 1n) return false;
  if (a < 0n) a = -a;
  while (b) [a, b] = [b, a % b];
  return a === 1n;
}

export function validKo(ko) {
  return Array.isArray(ko) && ko.length === 2 && ko.every(canonicalFraction);
}

function checkKo(value) {
  if (value.result === 'Ko' && !validKo(value.ko)) throw new Error('Invalid ko value');
}

export function compareValues(left, right) {
  checkKo(left);
  checkKo(right);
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
  checkKo(value);
  return value.result === 'Ko' ? `Ko(${value.ko.join(',')})` : value.result;
}

export function orderedInitialValues(entries, defending) {
  return [...entries]
    .sort(([, a], [, b]) => defending ? compareValues(b, a) : compareValues(a, b));
}
