import assert from 'node:assert/strict';
import { test } from 'node:test';
import { groupMarkers } from '../src/waveform-logs.js';

test('markers group by distance from the first in the group, and new ones leave earlier groups alone', () => {
    const at = (...times) => times.map((time) => ({ time }));
    assert.deepEqual(groupMarkers([], 10), []);
    assert.deepEqual(groupMarkers(at(0, 6, 12, 21, 22), 10), [at(0, 6), at(12, 21), at(22)]);
    assert.deepEqual(groupMarkers(at(0, 6, 12, 21, 22, 40), 10).slice(0, 2), [at(0, 6), at(12, 21)]);
});
