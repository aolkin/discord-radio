import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { dialogueValues, withStepLabels } from '../src/dialogues.js';
import { startingSettings } from '../src/game-settings.js';

const definition = JSON.parse(
    readFileSync(new URL('../../examples/dialogues/gatekeeper.json', import.meta.url), 'utf8'),
);

test('a running dialogue shows its shared vars and who is at which step', () => {
    const [, vars, conversations] = dialogueValues({
        definition,
        settings: startingSettings(definition),
        shared_vars: { 'let in': ['7'] },
        mode: 'direct_messages',
        conversations: [
            { player: '7', step: 'open', turn: null },
            { player: '8', step: 'gate', turn: 12 },
            { player: '9', step: 'removed', turn: null },
        ],
    });
    assert.deepEqual(vars.values, [{ name: 'let in', label: 'let in', text: '7' }]);
    assert.deepEqual(
        conversations.values.map(({ label, text }) => `${label}: ${text}`),
        [
            'Player 7: ended at step: Let in so far: {let in}.',
            'Player 8: at step: "What do you want?"',
            'Player 9: ended',
        ],
    );
});

test('an error of the bot names a step as the portal does', () => {
    const steps = [{ id: 'fqfyknfo', name: '', text: 'Who goes there?' }];
    assert.equal(withStepLabels(steps, "step 'fqfyknfo': no"), "step 'Who goes there?': no");
    assert.equal(withStepLabels(steps, "step 'gone': no"), "step 'gone': no");
});
