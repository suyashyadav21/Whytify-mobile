import test from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const { loopTarget } = require('../../assets/ab_loop.js');

test('loopTarget returns null before B and returns A at or past B', () => {
  assert.equal(loopTarget(null, 10), null);
  assert.equal(loopTarget({ a: 10, b: 10 }, 12), null);
  assert.equal(loopTarget({ a: 12.5, b: 25.0 }, 24.99), null);
  assert.equal(loopTarget({ a: 12.5, b: 25.0 }, 25.0), 12.5);
  assert.equal(loopTarget({ a: 12.5, b: 25.0 }, 25.03), 12.5);
});
