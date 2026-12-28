import { stepLabel } from './dialogue-editor-steps.js';
import { declaredValues, valueGroups } from './game-settings.js';

export const conversationModes = {
    shared: 'One for everyone, in the channel',
    direct_messages: 'One per player, in direct messages',
};

function conversationValue(steps, { player, step, turn }) {
    const place = steps.find(({ id }) => id === step);
    const at = place ? [`at step: ${stepLabel(steps, place)}`] : [];
    return {
        name: player ?? 'everyone',
        label: player === null ? 'Everyone' : `Player ${player}`,
        text: [...(turn === null ? ['ended'] : []), ...at].join(' '),
    };
}

export function dialogueValues({ definition, settings, shared_vars, mode, conversations }, guildChoices) {
    const shared = definition.vars.filter((item) => item.shared);
    return [
        ...valueGroups([
            { label: 'Settings', values: declaredValues(definition.settings, settings, guildChoices) },
            { label: 'Shared vars', values: declaredValues(shared, shared_vars, guildChoices) },
        ]),
        {
            label: `Conversations: ${conversationModes[mode]}`,
            values: conversations.map((conversation) => conversationValue(definition.steps, conversation)),
        },
    ];
}

// The bot calls a step without a name by its id.
export const withStepLabels = (steps, problem) =>
    problem.replace(/step '([^']*)'/g, (text, id) => {
        const step = steps.find((candidate) => candidate.id === id);
        return step ? `step '${stepLabel(steps, step)}'` : text;
    });
