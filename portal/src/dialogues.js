import { declaredValues, valueGroups } from './game-settings.js';

export const conversationModes = {
    shared: 'One shared',
    player_public: 'One per player, public',
    player_private: 'One per player, private',
    player_direct: 'One per player, in direct messages',
};

const privateMessageSeconds = 15 * 60;

const conversationValue = ({ player, step, turn }) => ({
    name: player ?? 'everyone',
    label: player === null ? 'Everyone' : `Player ${player}`,
    text: turn === null ? `ended at step ${step}` : `at step ${step}`,
});

export function dialogueValues({ definition, settings, shared_vars, mode, conversations }, guildChoices) {
    const shared = definition.vars.filter((item) => item.shared);
    return [
        ...valueGroups([
            { label: 'Settings', values: declaredValues(definition.settings, settings, guildChoices) },
            { label: 'Shared vars', values: declaredValues(shared, shared_vars, guildChoices) },
        ]),
        { label: `Conversations: ${conversationModes[mode]}`, values: conversations.map(conversationValue) },
    ];
}

function waitsBeforeMessages(node) {
    if (node === null || typeof node !== 'object') {
        return [];
    }
    return [
        ...(node.type === 'send' && node.delay ? [node.delay] : []),
        ...(node.timeout ? [node.timeout.seconds] : []),
        ...Object.values(node).flatMap(waitsBeforeMessages),
    ];
}

export const outlastsPrivateMessages = ({ definition, settings, mode }) =>
    mode === 'player_private' &&
    waitsBeforeMessages(definition.steps).some(
        ({ value, setting }) => (setting === undefined ? value : settings[setting]) > privateMessageSeconds,
    );
