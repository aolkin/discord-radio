import assert from 'node:assert/strict';
import { test } from 'node:test';
import { groupMarkers, parsePage, toMarker } from '../src/waveform-logs.js';

test('markers group by distance from the first in the group, and new ones leave earlier groups alone', () => {
    const at = (...times) => times.map((time) => ({ time }));
    assert.deepEqual(groupMarkers([], 10), []);
    assert.deepEqual(groupMarkers(at(0, 6, 12, 21, 22), 10), [at(0, 6), at(12, 21), at(22)]);
    assert.deepEqual(groupMarkers(at(0, 6, 12, 21, 22, 40), 10).slice(0, 2), [at(0, 6), at(12, 21)]);
});

test('markers list every logged value, with exact IDs', () => {
    const fields = (logType, content) =>
        toMarker(logType, { content: { timestamp: '2026-01-01T00:00:00Z', ...content } }).fields.map(
            ({ label, value }) => `${label}: ${value}`,
        );
    const details = {
        channel_status: null,
        duration_secs: 187.5,
        encoding: 'hex',
        message: 'JOHN',
        new_key: 0,
        playlist: 'night',
        playlist_played: 2,
        playlist_total: 9,
        requested: false,
        target_loops: 3,
    };
    assert.deepEqual(fields('dj', { event_type: 'tts_message', details }), [
        'Message: JOHN',
        'Encoding: hex',
        'Loops: 3',
        'Duration: 3:07',
        'Playlist: night (2/9)',
        'new key: 0',
    ]);
    assert.deepEqual(fields('dj', { event_type: 'noise', details: { duration_secs: 0.7 } }), ['Duration: 0.7s']);
    const member = parsePage('{"action":"joined","channel_id":300000000000000001,"user_id":100000000000000011,"username":"a"}');
    assert.deepEqual(fields('members', member), [
        'Username: a',
        'User ID: 100000000000000011',
        'Channel: 300000000000000001',
    ]);
});
