// A very small test helper for jsc: test(name, body), equal(actual, expected), done().
let count = 0;

export function test(name, body) {
  try {
    body();
    count += 1;
  } catch (error) {
    throw new Error(`${name}: ${error.message ?? error}`);
  }
}

export function equal(actual, expected) {
  const [a, b] = [actual, expected].map(value => JSON.stringify(value));
  if (a !== b) throw new Error(`expected ${b}, got ${a}`);
}

export function done() {
  print(`${count} JavaScript tests, all passed`);
}
