import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { dialogueValues, outlastsPrivateMessages } from '../src/dialogues.js';
import { startingSettings } from '../src/game-settings.js';

const definition = JSON.parse(
    readFileSync(new URL('../../examples/dialogues/gatekeeper.json', import.meta.url), 'utf8'),
);

test('a running dialogue shows its shared vars and who is at which step', () => {
    const [, vars, conversations] = dialogueValues({
        definition,
        settings: startingSettings(definition),
        shared_vars: { 'let in': ['7'] },
        mode: 'player_public',
        conversations: [
            { player: '7', step: 'open', turn: null },
            { player: '8', step: 'gate', turn: 12 },
        ],
    });
    assert.deepEqual(vars.values, [{ name: 'let in', label: 'let in', text: '7' }]);
    assert.deepEqual(
        conversations.values.map(({ label, text }) => `${label}: ${text}`),
        ['Player 7: ended at step open', 'Player 8: at step gate'],
    );
});

test('private conversations warn of a wait that Discord does not allow', () => {
    const form = { definition: structuredClone(definition), settings: startingSettings(definition) };
    const isWarned = (mode) => outlastsPrivateMessages({ ...form, mode });
    assert.ok(!isWarned('player_private'));
    form.settings.patience = 901;
    assert.ok(isWarned('player_private'));
    assert.ok(!isWarned('player_public'));
    assert.ok(!isWarned('player_direct'));

    form.settings.patience = 900;
    assert.ok(!isWarned('player_private'));
    const send = { type: 'send', text: 'Still there?', reply: false, delay: { value: 1000 } };
    form.definition.steps[0].actions.push({ type: 'if', condition: { script: 'true' }, actions: [send] });
    assert.ok(isWarned('player_private'));
});
